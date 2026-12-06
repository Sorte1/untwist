use oxc_allocator::{Box as ArenaBox, Vec as AVec};
use oxc_ast::ast::*;
use oxc_ast::builder::AstBuilder;
use oxc_ast_visit::{walk_mut, VisitMut};
use oxc_span::{GetSpan, Span, SPAN};
use oxc_str::{Ident, Str};
use oxc_syntax::reference::ReferenceId;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};
use untwist_core::ast_util::respan::fresh_span;

use super::shape::lifted_head;
use super::sites::Kind;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum StmtKey {
    Declares(SymbolId),
    Assigns(ReferenceId),
}

pub(super) fn statement_key(statement: &Statement<'_>) -> Option<StmtKey> {
    match statement {
        Statement::FunctionDeclaration(function) => {
            Some(StmtKey::Declares(function.id.as_ref()?.symbol_id.get()?))
        }
        Statement::VariableDeclaration(declaration) => {
            match &declaration.declarations.first()?.id {
                BindingPattern::BindingIdentifier(id) => {
                    Some(StmtKey::Declares(id.symbol_id.get()?))
                }
                _ => None,
            }
        }
        Statement::ExpressionStatement(statement) => match &statement.expression {
            Expression::AssignmentExpression(assign) => match &assign.left {
                AssignmentTarget::AssignmentTargetIdentifier(id) => {
                    Some(StmtKey::Assigns(id.reference_id.get()?))
                }
                _ => None,
            },
            _ => None,
        },
        _ => None,
    }
}

fn site_callee(expr: &Expression<'_>) -> Option<(ReferenceId, bool)> {
    let (call, member) = match expr.without_parentheses() {
        Expression::StaticMemberExpression(m) => (&m.object, true),
        Expression::ComputedMemberExpression(m) => (&m.object, true),
        _ => (expr, false),
    };
    let callee = match call.without_parentheses() {
        Expression::CallExpression(call) => &call.callee,
        Expression::NewExpression(new) => &new.callee,
        _ => return None,
    };
    match callee.without_parentheses() {
        Expression::Identifier(id) => Some((id.reference_id.get()?, member)),
        _ => None,
    }
}

fn store_reference(expr: &Expression<'_>) -> Option<ReferenceId> {
    match expr.without_parentheses() {
        Expression::AssignmentExpression(assign) => match &assign.left {
            AssignmentTarget::AssignmentTargetIdentifier(id) => id.reference_id.get(),
            _ => None,
        },
        _ => None,
    }
}

pub(super) struct Restore {
    pub(super) fns: SymbolId,
    pub(super) names: Vec<String>,
    pub(super) exact: Vec<bool>,
    pub(super) lifted: Vec<bool>,
}

pub(super) struct Rewrite<'b, 'a> {
    pub(super) builder: &'b AstBuilder<'a>,
    pub(super) standalone: FxHashMap<(ReferenceId, bool), (String, Kind, Option<String>)>,
    pub(super) pairs: FxHashMap<ReferenceId, String>,
    pub(super) machines: FxHashMap<StmtKey, Restore>,
    pub(super) removals: FxHashSet<StmtKey>,
    pub(super) applied: usize,
    pub(super) failed: bool,
}

impl<'a> Rewrite<'_, 'a> {
    fn span(&mut self) -> Span {
        match fresh_span() {
            Some(span) => span,
            None => {
                self.failed = true;
                SPAN
            }
        }
    }

    fn ident(&self, name: &str) -> Ident<'a> {
        Ident::from_str_in(name, self.builder)
    }

    fn reference(&mut self, name: &str) -> Expression<'a> {
        let span = self.span();
        Expression::new_identifier(span, self.ident(name), self.builder)
    }

    fn call(&mut self, name: &str, arguments: AVec<'a, Argument<'a>>) -> Expression<'a> {
        let callee = self.reference(name);
        let span = self.span();
        Expression::new_call_expression(span, callee, None, arguments, false, self.builder)
    }

    fn on_receiver(&mut self, value: Expression<'a>, property: &str) -> Expression<'a> {
        let key_span = self.span();
        let key = PropertyKey::new_string_literal(
            key_span,
            Str::from_str_in(property, self.builder),
            None,
            self.builder,
        );
        let entry_span = self.span();
        let entry = ObjectPropertyKind::new_object_property(
            entry_span,
            PropertyKind::Init,
            key,
            value,
            false,
            false,
            true,
            self.builder,
        );
        let object_span = self.span();
        let object = Expression::new_object_expression(
            object_span,
            AVec::from_array_in([entry], self.builder),
            self.builder,
        );
        let read_span = self.span();
        let read = Expression::new_string_literal(
            read_span,
            Str::from_str_in(property, self.builder),
            None,
            self.builder,
        );
        let span = self.span();
        Expression::new_computed_member_expression(span, object, read, false, self.builder)
    }

    fn arguments(&mut self, store: Expression<'a>) -> AVec<'a, Argument<'a>> {
        let mut arguments = AVec::new_in(self.builder);
        let Expression::AssignmentExpression(assign) = store.without_parentheses_owned() else {
            self.failed = true;
            return arguments;
        };
        let Expression::ArrayExpression(array) = assign.unbox().right.without_parentheses_owned()
        else {
            self.failed = true;
            return arguments;
        };
        for element in array.unbox().elements {
            match element {
                ArrayExpressionElement::SpreadElement(spread) => {
                    arguments.push(Argument::SpreadElement(spread));
                }
                ArrayExpressionElement::Elision(_) => self.failed = true,
                other => arguments.push(Argument::from(other.into_expression())),
            }
        }
        arguments
    }

    fn pair(&mut self, rebuilt: &mut AVec<'a, Expression<'a>>, name: &str) {
        let Some(store) = rebuilt.pop() else {
            self.failed = true;
            return;
        };
        let arguments = self.arguments(store);
        rebuilt.push(self.call(name, arguments));
        self.applied += 1;
    }

    fn sequence(&mut self, it: &mut Expression<'a>) {
        let Expression::SequenceExpression(sequence) = it else {
            return;
        };
        let keyed =
            |e: &Expression<'_>| store_reference(e).is_some_and(|r| self.pairs.contains_key(&r));
        if !sequence.expressions.iter().any(keyed) {
            return;
        }
        let taken: Vec<Expression<'a>> = sequence.expressions.drain(..).collect();
        let mut rebuilt = AVec::new_in(self.builder);
        let mut pending: Option<String> = None;
        for expression in taken {
            if let Some(name) = pending.take() {
                self.pair(&mut rebuilt, &name);
                continue;
            }
            let key = store_reference(&expression).and_then(|r| self.pairs.remove(&r));
            pending = key;
            rebuilt.push(expression);
        }
        if pending.is_some() {
            self.failed = true;
        }
        if rebuilt.len() == 1 {
            *it = rebuilt
                .pop()
                .unwrap_or_else(|| Expression::new_null_literal(SPAN, self.builder));
            return;
        }
        sequence.expressions = rebuilt;
    }

    fn var_head(&mut self, function: &mut Function<'a>) -> Option<ArenaBox<'a, ArrayPattern<'a>>> {
        let body = function.body.as_mut()?;
        let Statement::VariableDeclaration(declaration) = body.statements.first_mut()? else {
            return None;
        };
        if declaration.declarations.is_empty() {
            return None;
        }
        let declarator = declaration.declarations.remove(0);
        if declaration.declarations.is_empty() {
            body.statements.remove(0);
        }
        match declarator.id {
            BindingPattern::ArrayPattern(pattern) => Some(pattern),
            _ => None,
        }
    }

    fn binding(&self, target: &AssignmentTarget<'a>) -> Option<BindingPattern<'a>> {
        match target {
            AssignmentTarget::AssignmentTargetIdentifier(id) => Some(
                BindingPattern::new_binding_identifier(id.span, id.name, self.builder),
            ),
            _ => None,
        }
    }

    fn lifted_head(
        &mut self,
        function: &mut Function<'a>,
    ) -> Option<ArenaBox<'a, ArrayPattern<'a>>> {
        let body = function.body.as_mut()?;
        let lets = lifted_head(&body.statements);
        let Statement::ExpressionStatement(unpack) = body.statements.get(lets)? else {
            return None;
        };
        let Expression::AssignmentExpression(assign) = &unpack.expression else {
            return None;
        };
        let AssignmentTarget::ArrayAssignmentTarget(array) = &assign.left else {
            return None;
        };
        let mut elements = AVec::new_in(self.builder);
        for element in &array.elements {
            let target = element.as_ref()?.as_assignment_target()?;
            elements.push(Some(self.binding(target)?));
        }
        let rest = match &array.rest {
            Some(rest) => Some(BindingRestElement::boxed(
                rest.span,
                self.binding(&rest.target)?,
                self.builder,
            )),
            None => None,
        };
        let pattern = ArrayPattern::boxed(array.span, elements, rest, self.builder);
        body.statements.drain(..=lets);
        Some(pattern)
    }

    fn params(&mut self, function: &mut Function<'a>, (exact, lifted): (bool, bool)) {
        let pattern = match lifted {
            true => self.lifted_head(function),
            false => self.var_head(function),
        };
        let Some(pattern) = pattern else {
            self.failed = true;
            return;
        };
        if exact {
            let span = pattern.span;
            let argument = BindingPattern::ArrayPattern(pattern);
            let rest = BindingRestElement::new(span, argument, self.builder);
            function.params.rest = Some(FormalParameterRest::boxed(
                span,
                AVec::new_in(self.builder),
                rest,
                None,
                self.builder,
            ));
            return;
        }
        let pattern = pattern.unbox();
        let mut items = AVec::new_in(self.builder);
        for element in pattern.elements {
            let Some(element) = element else {
                self.failed = true;
                return;
            };
            items.push(FormalParameter::new(
                element.span(),
                AVec::new_in(self.builder),
                element,
                None,
                None,
                false,
                None,
                false,
                false,
                self.builder,
            ));
        }
        function.params.items = items;
        function.params.rest = pattern.rest.map(|rest| {
            let rest = rest.unbox();
            FormalParameterRest::boxed(
                rest.span,
                AVec::new_in(self.builder),
                rest,
                None,
                self.builder,
            )
        });
    }

    fn declaration(
        &mut self,
        value: Expression<'a>,
        name: &str,
        (head, exact, lifted): (bool, bool, bool),
    ) -> Option<Statement<'a>> {
        let Expression::FunctionExpression(mut function) = value else {
            return None;
        };
        if head || lifted {
            self.params(&mut function, (exact, lifted));
        }
        function.r#type = FunctionType::FunctionDeclaration;
        let span = self.span();
        function.id = Some(BindingIdentifier::new(span, self.ident(name), self.builder));
        Some(Statement::FunctionDeclaration(function))
    }

    fn restore(&mut self, statement: Statement<'a>, restore: &Restore) -> Vec<Statement<'a>> {
        let mut out = Vec::new();
        let Some(mut dispatcher) = dispatcher_function(statement) else {
            self.failed = true;
            return out;
        };
        let Some(body) = dispatcher.body.as_mut() else {
            self.failed = true;
            return out;
        };
        let mut table = None;
        for statement in body.statements.iter_mut() {
            let Statement::VariableDeclaration(declaration) = statement else {
                continue;
            };
            for declarator in declaration.declarations.iter_mut() {
                let ours = matches!(&declarator.id, BindingPattern::BindingIdentifier(id)
                    if id.symbol_id.get() == Some(restore.fns));
                if ours {
                    table = declarator.init.take();
                }
            }
        }
        let Some(Expression::ObjectExpression(table)) = table else {
            self.failed = true;
            return out;
        };
        let properties = table.unbox().properties;
        if properties.len() != restore.names.len() {
            self.failed = true;
            return out;
        }
        for (at, (property, name)) in properties.into_iter().zip(&restore.names).enumerate() {
            let exact = restore.exact.get(at).copied().unwrap_or(true);
            let lifted = restore.lifted.get(at).copied().unwrap_or(false);
            let ObjectPropertyKind::ObjectProperty(property) = property else {
                self.failed = true;
                return out;
            };
            let property = property.unbox();
            let head = match &property.value {
                Expression::FunctionExpression(function) => function
                    .body
                    .as_ref()
                    .and_then(|b| b.statements.first())
                    .is_some_and(is_head),
                _ => false,
            };
            match self.declaration(property.value, name, (head && !lifted, exact, lifted)) {
                Some(statement) => out.push(statement),
                None => {
                    self.failed = true;
                    return out;
                }
            }
        }
        self.applied += 1;
        out
    }
}

fn dispatcher_function<'a>(statement: Statement<'a>) -> Option<ArenaBox<'a, Function<'a>>> {
    let value = match statement {
        Statement::FunctionDeclaration(function) => return Some(function),
        Statement::VariableDeclaration(declaration) => {
            declaration.unbox().declarations.into_iter().next()?.init?
        }
        Statement::ExpressionStatement(statement) => match statement.unbox().expression {
            Expression::AssignmentExpression(assign) => assign.unbox().right,
            _ => return None,
        },
        _ => return None,
    };
    match value {
        Expression::FunctionExpression(function) => Some(function),
        _ => None,
    }
}

fn is_head(statement: &Statement<'_>) -> bool {
    let Statement::VariableDeclaration(declaration) = statement else {
        return false;
    };
    matches!(
        (declaration.kind, declaration.declarations.as_slice()),
        (VariableDeclarationKind::Var, [declarator, ..])
            if matches!(declarator.id, BindingPattern::ArrayPattern(_))
                && matches!(declarator.init, Some(Expression::Identifier(_)))
    )
}

trait Unparen<'a> {
    fn without_parentheses_owned(self) -> Expression<'a>;
}

impl<'a> Unparen<'a> for Expression<'a> {
    fn without_parentheses_owned(self) -> Expression<'a> {
        match self {
            Expression::ParenthesizedExpression(paren) => {
                paren.unbox().expression.without_parentheses_owned()
            }
            other => other,
        }
    }
}

fn lead_mut<'k, 'a>(statement: &'k mut Statement<'a>) -> Option<&'k mut Expression<'a>> {
    let value = match statement {
        Statement::ExpressionStatement(statement) => &mut statement.expression,
        Statement::ReturnStatement(ret) => ret.argument.as_mut()?,
        Statement::VariableDeclaration(declaration) => {
            let [declarator] = declaration.declarations.as_mut_slice() else {
                return None;
            };
            declarator.init.as_mut()?
        }
        _ => return None,
    };
    let assigned = matches!(value, Expression::AssignmentExpression(assign)
        if matches!(assign.left, AssignmentTarget::AssignmentTargetIdentifier(_)));
    if !assigned {
        return Some(value);
    }
    match value {
        Expression::AssignmentExpression(assign) => Some(&mut assign.right),
        _ => None,
    }
}

fn statement_store(statement: &Statement<'_>) -> Option<ReferenceId> {
    match statement {
        Statement::ExpressionStatement(statement) => store_reference(&statement.expression),
        _ => None,
    }
}

impl<'a> Rewrite<'_, 'a> {
    fn statement_pairs(&mut self, it: &mut AVec<'a, Statement<'a>>) {
        let keyed =
            |s: &Statement<'_>| statement_store(s).is_some_and(|r| self.pairs.contains_key(&r));
        if !it.iter().any(keyed) {
            return;
        }
        let taken: Vec<Statement<'a>> = it.drain(..).collect();
        let mut pending: Option<(String, Expression<'a>)> = None;
        for mut statement in taken {
            if let Some((name, store)) = pending.take() {
                let arguments = self.arguments(store);
                let call = self.call(&name, arguments);
                match lead_mut(&mut statement) {
                    Some(lead) => *lead = call,
                    None => self.failed = true,
                }
                self.applied += 1;
                it.push(statement);
                continue;
            }
            let name = statement_store(&statement).and_then(|r| self.pairs.remove(&r));
            match (name, statement) {
                (Some(name), Statement::ExpressionStatement(store)) => {
                    pending = Some((name, store.unbox().expression));
                }
                (_, statement) => it.push(statement),
            }
        }
        if pending.is_some() {
            self.failed = true;
        }
    }
}

impl<'a> VisitMut<'a> for Rewrite<'_, 'a> {
    fn visit_expression(&mut self, it: &mut Expression<'a>) {
        walk_mut::walk_expression(self, it);
        let site = site_callee(it).and_then(|key| self.standalone.remove(&key));
        if let Some((name, kind, receiver)) = site {
            let value = match kind {
                Kind::NonCall => self.reference(&name),
                _ => self.call(&name, AVec::new_in(self.builder)),
            };
            *it = match receiver {
                Some(property) => self.on_receiver(value, &property),
                None => value,
            };
            self.applied += 1;
            return;
        }
        if !self.pairs.is_empty() {
            self.sequence(it);
        }
    }

    fn visit_statements(&mut self, it: &mut AVec<'a, Statement<'a>>) {
        walk_mut::walk_statements(self, it);
        if !self.pairs.is_empty() {
            self.statement_pairs(it);
        }
        let hits = it
            .iter()
            .filter_map(statement_key)
            .any(|key| self.removals.contains(&key) || self.machines.contains_key(&key));
        if !hits {
            return;
        }
        let taken: Vec<Statement<'a>> = it.drain(..).collect();
        for statement in taken {
            let key = statement_key(&statement);
            if key.is_some_and(|key| self.removals.remove(&key)) {
                self.applied += 1;
                continue;
            }
            match key.and_then(|key| self.machines.remove(&key)) {
                Some(restore) => {
                    let restored = self.restore(statement, &restore);
                    it.extend(restored);
                }
                None => it.push(statement),
            }
        }
    }
}
