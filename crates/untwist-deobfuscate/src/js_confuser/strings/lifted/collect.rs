use oxc_allocator::Vec as AVec;
use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_span::{GetSpan, Span};
use oxc_syntax::operator::AssignmentOperator;
use oxc_syntax::scope::ScopeId;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};
use untwist_core::semantic::is_foreign_global;

use super::super::super::refs::{scan_function, Refs};
use super::super::super::tokens::FIXED;
use super::shape::{decoder_sink, getter_links, plain_text, text_decoding};

#[derive(Clone, Copy)]
pub(super) enum Value<'k, 'a> {
    Function(&'k Function<'a>),
    Other(&'k Expression<'a>),
}

pub(super) struct FnFacts {
    pub(super) span: Span,
    pub(super) getter: Option<(SymbolId, SymbolId)>,
    pub(super) sink: Option<SymbolId>,
    pub(super) decoding: Option<(SymbolId, SymbolId)>,
    pub(super) plain: Option<String>,
    pub(super) strict: bool,
    pub(super) outside: Option<Vec<SymbolId>>,
    pub(super) reads: FxHashMap<SymbolId, usize>,
}

pub(super) struct LiftDef {
    pub(super) statement: Span,
    pub(super) top: Option<usize>,
    pub(super) early: bool,
    pub(super) assigned: bool,
    pub(super) function: Option<FnFacts>,
}

#[derive(Default)]
pub(in super::super) struct Lift {
    pub(super) defs: FxHashMap<SymbolId, Vec<LiftDef>>,
    pub(super) bare: FxHashMap<SymbolId, (Span, Vec<SymbolId>)>,
    pub(super) top_inert: Vec<bool>,
}

fn bare_symbols(statement: &Statement<'_>) -> Option<Vec<SymbolId>> {
    let Statement::VariableDeclaration(declaration) = statement else {
        return None;
    };
    declaration
        .declarations
        .iter()
        .map(|d| d.init.is_none().then(|| binding(d)).flatten())
        .collect()
}

pub(super) fn symbol_of(expr: &Expression<'_>, scoping: &Scoping) -> Option<SymbolId> {
    match expr.without_parentheses() {
        Expression::Identifier(id) => scoping.get_reference(id.reference_id.get()?).symbol_id(),
        _ => None,
    }
}

pub(in crate::js_confuser) fn rest_symbol(function: &Function<'_>) -> Option<SymbolId> {
    match &function.params.rest.as_ref()?.rest.argument {
        BindingPattern::BindingIdentifier(id) => id.symbol_id.get(),
        _ => None,
    }
}

fn plain_value(expr: &Expression<'_>) -> bool {
    matches!(
        expr.without_parentheses(),
        Expression::FunctionExpression(_)
            | Expression::ArrowFunctionExpression(_)
            | Expression::StringLiteral(_)
            | Expression::NumericLiteral(_)
            | Expression::BooleanLiteral(_)
            | Expression::NullLiteral(_)
    )
}

fn quiet_default(expr: &Expression<'_>) -> bool {
    match expr.without_parentheses() {
        Expression::ObjectExpression(object) => object.properties.is_empty(),
        Expression::ArrayExpression(array) => array.elements.is_empty(),
        other => plain_value(other),
    }
}

fn quiet_element(element: &Option<AssignmentTargetMaybeDefault<'_>>) -> bool {
    match element {
        Some(AssignmentTargetMaybeDefault::AssignmentTargetIdentifier(_)) | None => true,
        Some(AssignmentTargetMaybeDefault::AssignmentTargetWithDefault(it)) => {
            matches!(it.binding, AssignmentTarget::AssignmentTargetIdentifier(_))
                && quiet_default(&it.init)
        }
        _ => false,
    }
}

pub(super) fn unpacks(statement: &Statement<'_>, rest: SymbolId, scoping: &Scoping) -> bool {
    let Statement::ExpressionStatement(expression) = statement else {
        return false;
    };
    let Expression::AssignmentExpression(assign) = &expression.expression else {
        return false;
    };
    let AssignmentTarget::ArrayAssignmentTarget(target) = &assign.left else {
        return false;
    };
    let rest_ok = target
        .rest
        .as_ref()
        .is_none_or(|r| matches!(r.target, AssignmentTarget::AssignmentTargetIdentifier(_)));
    assign.operator == AssignmentOperator::Assign
        && rest_ok
        && target.elements.iter().all(quiet_element)
        && symbol_of(&assign.right, scoping) == Some(rest)
}

pub(in crate::js_confuser) fn inert(
    statement: &Statement<'_>,
    rest: Option<SymbolId>,
    scoping: &Scoping,
) -> bool {
    match statement {
        Statement::FunctionDeclaration(_) => true,
        Statement::VariableDeclaration(declaration) => declaration.declarations.iter().all(|d| {
            matches!(d.id, BindingPattern::BindingIdentifier(_))
                && d.init.as_ref().is_none_or(plain_value)
        }),
        Statement::ExpressionStatement(expression) => match &expression.expression {
            Expression::AssignmentExpression(assign)
                if matches!(assign.left, AssignmentTarget::AssignmentTargetIdentifier(_)) =>
            {
                assign.operator == AssignmentOperator::Assign && plain_value(&assign.right)
            }
            _ => rest.is_some_and(|rest| unpacks(statement, rest, scoping)),
        },
        _ => false,
    }
}

fn definitions<'k, 'a>(
    statement: &'k Statement<'a>,
    scoping: &Scoping,
) -> Vec<(SymbolId, Value<'k, 'a>, bool)> {
    let value = |expr: &'k Expression<'a>| match expr.without_parentheses() {
        Expression::FunctionExpression(function) => Value::Function(function),
        _ => Value::Other(expr),
    };
    match statement {
        Statement::FunctionDeclaration(function) => function
            .id
            .as_ref()
            .and_then(|id| id.symbol_id.get())
            .map(|symbol| vec![(symbol, Value::Function(function), false)])
            .unwrap_or_default(),
        Statement::VariableDeclaration(declaration) => declaration
            .declarations
            .iter()
            .filter_map(|d| match (&d.id, &d.init) {
                (BindingPattern::BindingIdentifier(id), Some(init)) => {
                    Some((id.symbol_id.get()?, value(init), false))
                }
                _ => None,
            })
            .collect(),
        Statement::ExpressionStatement(expression) => match &expression.expression {
            Expression::AssignmentExpression(assign)
                if assign.operator == AssignmentOperator::Assign =>
            {
                let AssignmentTarget::AssignmentTargetIdentifier(id) = &assign.left else {
                    return Vec::new();
                };
                let symbol = id
                    .reference_id
                    .get()
                    .and_then(|r| scoping.get_reference(r).symbol_id());
                symbol
                    .map(|s| vec![(s, value(&assign.right), true)])
                    .unwrap_or_default()
            }
            _ => Vec::new(),
        },
        _ => Vec::new(),
    }
}

fn facts(function: &Function<'_>, scoping: &Scoping) -> FnFacts {
    let getter = getter_links(function, scoping);
    let sink = decoder_sink(function, scoping);
    let decoding = text_decoding(function, scoping);
    let wanted = getter.is_some() || sink.is_some() || decoding.is_some();
    let refs = wanted.then(|| scan_function(function, scoping));
    let own = function.scope_id.get();
    let outside = match (&refs, sink, own) {
        (Some(refs), Some(_), Some(own)) => outside_of(refs, own, scoping),
        _ => None,
    };
    let mut reads: FxHashMap<SymbolId, usize> = FxHashMap::default();
    for (r, _) in refs.iter().flat_map(|refs| refs.all.iter()) {
        if let Some(symbol) = r.symbol.filter(|_| !r.write) {
            *reads.entry(symbol).or_default() += 1;
        }
    }
    FnFacts {
        span: function.span,
        getter,
        sink,
        decoding,
        plain: sink.and_then(|_| plain_text(function, scoping)),
        strict: own.is_some_and(|s| scoping.scope_flags(s).is_strict_mode()),
        outside,
        reads,
    }
}

fn outside_of(refs: &Refs<'_>, own: ScopeId, scoping: &Scoping) -> Option<Vec<SymbolId>> {
    let mut outside: Vec<SymbolId> = Vec::new();
    for (r, name) in &refs.all {
        match r.symbol {
            None if FIXED.contains(name) && !is_foreign_global(name) => {}
            None => return None,
            Some(symbol) => {
                let within = scoping
                    .scope_ancestors(scoping.symbol_scope_id(symbol))
                    .any(|scope| scope == own);
                if !within && !outside.contains(&symbol) {
                    outside.push(symbol);
                }
            }
        }
    }
    Some(outside)
}

impl Lift {
    pub(in super::super) fn list(
        &mut self,
        statements: &[Statement<'_>],
        (top, hoists): (bool, bool),
        rest: Option<SymbolId>,
        scoping: &Scoping,
    ) {
        let mut inert_so_far = true;
        for (index, statement) in statements.iter().enumerate() {
            for (symbol, value, assigned) in definitions(statement, scoping) {
                let function = match value {
                    Value::Function(function) => Some(facts(function, scoping)),
                    Value::Other(_) => None,
                };
                self.defs.entry(symbol).or_default().push(LiftDef {
                    statement: statement.span(),
                    top: top.then_some(index),
                    early: inert_so_far
                        || (hoists && matches!(statement, Statement::FunctionDeclaration(_))),
                    assigned,
                    function,
                });
            }
            if let Some(symbols) = bare_symbols(statement) {
                for symbol in &symbols {
                    self.bare
                        .insert(*symbol, (statement.span(), symbols.clone()));
                }
            }
            let quiet = inert(statement, rest, scoping);
            inert_so_far &= quiet;
            if top {
                self.top_inert.push(quiet);
            }
        }
    }
}

pub(super) fn top_values<'k, 'a>(
    program: &'k Program<'a>,
    scoping: &Scoping,
) -> FxHashMap<SymbolId, &'k Expression<'a>> {
    let mut values = FxHashMap::default();
    for statement in super::super::super::root::body(program) {
        for (symbol, value, _) in definitions(statement, scoping) {
            if let Value::Other(expr) = value {
                values.insert(symbol, expr);
            }
        }
    }
    values
}

fn binding(declarator: &VariableDeclarator<'_>) -> Option<SymbolId> {
    match &declarator.id {
        BindingPattern::BindingIdentifier(id) => id.symbol_id.get(),
        _ => None,
    }
}

struct Pruner<'d, 's> {
    dead: &'d FxHashSet<SymbolId>,
    scoping: &'s Scoping,
    removed: FxHashSet<SymbolId>,
    undeclared: FxHashSet<SymbolId>,
}

impl Pruner<'_, '_> {
    fn defines_dead(&mut self, statement: &Statement<'_>) -> bool {
        if !matches!(
            statement,
            Statement::FunctionDeclaration(_) | Statement::ExpressionStatement(_)
        ) {
            return false;
        }
        let found = definitions(statement, self.scoping);
        let dead = !found.is_empty() && found.iter().all(|(s, _, _)| self.dead.contains(s));
        if dead {
            self.removed.extend(found.iter().map(|(s, _, _)| *s));
        }
        dead
    }

    fn unused_let(
        &self,
        kind: VariableDeclarationKind,
        declarator: &VariableDeclarator<'_>,
    ) -> bool {
        kind == VariableDeclarationKind::Let
            && declarator.init.is_none()
            && binding(declarator)
                .is_some_and(|s| self.scoping.get_resolved_reference_ids(s).is_empty())
    }

    fn list<'a>(&mut self, statements: &mut AVec<'a, Statement<'a>>, top: bool) {
        statements.retain(|s| !self.defines_dead(s));
        for statement in statements.iter_mut() {
            let Statement::VariableDeclaration(declaration) = statement else {
                continue;
            };
            let kind = declaration.kind;
            declaration.declarations.retain(|d| {
                if !top && self.unused_let(kind, d) {
                    return false;
                }
                let Some(symbol) = binding(d).filter(|s| self.dead.contains(s)) else {
                    return true;
                };
                match d.init.is_some() {
                    true => self.removed.insert(symbol),
                    false => self.undeclared.insert(symbol),
                };
                false
            });
        }
        statements.retain(
            |s| !matches!(s, Statement::VariableDeclaration(d) if d.declarations.is_empty()),
        );
        for statement in statements.iter_mut() {
            self.nested(statement);
        }
    }

    fn function<'a>(&mut self, function: &mut Function<'a>) {
        if let Some(body) = function.body.as_mut() {
            self.list(&mut body.statements, false);
        }
    }

    fn single<'a>(&mut self, statement: &mut Statement<'a>) {
        match statement {
            Statement::BlockStatement(block) => self.list(&mut block.body, false),
            other => self.nested(other),
        }
    }

    fn nested<'a>(&mut self, statement: &mut Statement<'a>) {
        match statement {
            Statement::FunctionDeclaration(function) => self.function(function),
            Statement::VariableDeclaration(declaration) => {
                for d in declaration.declarations.iter_mut() {
                    if let Some(Expression::FunctionExpression(function)) = d.init.as_mut() {
                        self.function(function);
                    }
                }
            }
            Statement::ExpressionStatement(expression) => {
                if let Expression::AssignmentExpression(assign) = &mut expression.expression {
                    if let Expression::FunctionExpression(function) = &mut assign.right {
                        self.function(function);
                    }
                }
            }
            Statement::BlockStatement(block) => self.list(&mut block.body, false),
            Statement::ForStatement(it) => self.single(&mut it.body),
            Statement::ForInStatement(it) => self.single(&mut it.body),
            Statement::ForOfStatement(it) => self.single(&mut it.body),
            Statement::WhileStatement(it) => self.single(&mut it.body),
            Statement::DoWhileStatement(it) => self.single(&mut it.body),
            Statement::LabeledStatement(it) => self.single(&mut it.body),
            Statement::IfStatement(it) => {
                self.single(&mut it.consequent);
                if let Some(alternate) = it.alternate.as_mut() {
                    self.single(alternate);
                }
            }
            Statement::TryStatement(it) => {
                self.list(&mut it.block.body, false);
                if let Some(handler) = it.handler.as_mut() {
                    self.list(&mut handler.body.body, false);
                }
                if let Some(finalizer) = it.finalizer.as_mut() {
                    self.list(&mut finalizer.body, false);
                }
            }
            _ => {}
        }
    }
}

pub(in super::super) struct Pruned {
    pub(in super::super) removed: FxHashSet<SymbolId>,
    pub(in super::super) undeclared: FxHashSet<SymbolId>,
}

pub(super) fn prune<'a>(
    program: &mut Program<'a>,
    dead: &FxHashSet<SymbolId>,
    scoping: &Scoping,
) -> Pruned {
    let mut pruner = Pruner {
        dead,
        scoping,
        removed: FxHashSet::default(),
        undeclared: FxHashSet::default(),
    };
    super::super::super::root::with_body_mut(program, |body| pruner.list(body, true));
    Pruned {
        removed: pruner.removed,
        undeclared: pruner.undeclared,
    }
}
