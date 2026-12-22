use oxc_ast::ast::*;
use oxc_ast_visit::{walk_js, VisitJs};
use oxc_semantic::Scoping;
use oxc_span::{GetSpan, Span};
use oxc_syntax::operator::{AssignmentOperator, UnaryOperator};
use oxc_syntax::scope::ScopeFlags;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};
use untwist_core::ast_util::js_text::js_text;
use untwist_core::ast_util::prop::targeted_member;

use super::super::node_builtins::{loaded_builtin, loader_is_real, Builtin};
use super::record::{sealed_record, Record};
use super::{binding_symbol, index_key, key_name, names, symbol_of, Resolve, Shape};

const EXPORTS: &str = "exports";

pub(super) fn builtin_calls<'a>(
    (program, scoping, resolve): (&'a Program<'a>, &Scoping, Resolve<'_>),
    (shape, cache_read): (&Shape<'a>, bool),
    elements: &'a Expression<'a>,
    calls: &[(Span, String)],
) -> (Vec<(Span, Builtin)>, Vec<Span>) {
    if calls.is_empty() {
        return (Vec::new(), Vec::new());
    }
    let externals = external_modules(scoping, resolve, elements);
    if externals.is_empty() || !loader_is_real(scoping) {
        return (Vec::new(), Vec::new());
    }
    let Some(record) = sealed_record(program, scoping, shape, cache_read) else {
        return (Vec::new(), Vec::new());
    };
    if !RequireBody::returns_record_exports(scoping, resolve, shape, &record) {
        return (Vec::new(), Vec::new());
    }
    let found = calls
        .iter()
        .filter_map(|(span, key)| {
            externals
                .get(key.as_str())
                .map(|(found, _)| (*span, *found))
        })
        .collect();
    (found, externals.values().map(|(_, load)| *load).collect())
}

fn table_entries<'a>(elements: &'a Expression<'a>) -> Vec<(String, &'a Expression<'a>)> {
    match elements.without_parentheses() {
        Expression::ArrayExpression(array) => array
            .elements
            .iter()
            .enumerate()
            .filter_map(|(index, element)| Some((index.to_string(), element.as_expression()?)))
            .collect(),
        Expression::ObjectExpression(object) => object
            .properties
            .iter()
            .filter_map(|property| {
                let ObjectPropertyKind::ObjectProperty(p) = property else {
                    return None;
                };
                let key = match &p.key {
                    PropertyKey::StaticIdentifier(id) if !p.computed => id.name.to_string(),
                    PropertyKey::StringLiteral(text) => js_text(text.value).into_owned(),
                    PropertyKey::NumericLiteral(number) => index_key(number.value)?,
                    _ => return None,
                };
                Some((key, &p.value))
            })
            .collect(),
        _ => Vec::new(),
    }
}

fn external_modules(
    scoping: &Scoping,
    resolve: Resolve<'_>,
    elements: &Expression<'_>,
) -> FxHashMap<String, (Builtin, Span)> {
    let entries = table_entries(elements);
    let mut found = FxHashMap::default();
    for (key, value) in &entries {
        let unique = entries.iter().filter(|(other, _)| other == key).count() == 1;
        if let Some(builtin) = external_module(scoping, resolve, value).filter(|_| unique) {
            found.insert(key.clone(), builtin);
        }
    }
    found
}

fn module_parts<'a>(
    value: &'a Expression<'a>,
) -> Option<(&'a FormalParameters<'a>, &'a FunctionBody<'a>)> {
    match value.without_parentheses() {
        Expression::FunctionExpression(func) if !func.generator && !func.r#async => {
            Some((&func.params, func.body.as_ref()?))
        }
        Expression::ArrowFunctionExpression(arrow) if !arrow.r#async => match &arrow.body {
            ArrowFunctionBody::FunctionBody(body) => Some((&arrow.params, body)),
            _ => None,
        },
        _ => None,
    }
}

fn external_module(
    scoping: &Scoping,
    resolve: Resolve<'_>,
    value: &Expression<'_>,
) -> Option<(Builtin, Span)> {
    let (params, body) = module_parts(value)?;
    let module = params.items.first().and_then(binding_symbol)?;
    if crate::calls::agnostic::rebound(scoping, module)
        || scoping.get_resolved_reference_ids(module).len() != 1
    {
        return None;
    }
    let mut stores = body.statements.iter().filter(|statement| !inert(statement));
    let (Some(Statement::ExpressionStatement(store)), None) = (stores.next(), stores.next()) else {
        return None;
    };
    let Expression::AssignmentExpression(assign) = store.expression.without_parentheses() else {
        return None;
    };
    let target = assign.left.as_member_expression()?;
    let exported = assign.operator == AssignmentOperator::Assign
        && names(scoping, target.object(), module)
        && key_name(target, resolve).as_deref() == Some(EXPORTS);
    let builtin = loaded_builtin(scoping, resolve, &assign.right).filter(|_| exported)?;
    Some((builtin, assign.right.without_parentheses().span()))
}

fn inert(statement: &Statement<'_>) -> bool {
    match statement {
        Statement::FunctionDeclaration(_) => true,
        Statement::VariableDeclaration(decl) => decl.declarations.iter().all(|declarator| {
            matches!(declarator.id, BindingPattern::BindingIdentifier(_))
                && declarator.init.as_ref().is_none_or(|init| {
                    matches!(
                        init.without_parentheses(),
                        Expression::Identifier(_)
                            | Expression::FunctionExpression(_)
                            | Expression::ArrowFunctionExpression(_)
                    )
                })
        }),
        _ => false,
    }
}

fn last_value<'k, 'a>(expr: &'k Expression<'a>) -> &'k Expression<'a> {
    match expr.without_parentheses() {
        Expression::SequenceExpression(seq) => seq.expressions.last().map_or(expr, last_value),
        other => other,
    }
}

fn literal_at_end(expr: &Expression<'_>, literal: Span) -> bool {
    match expr.without_parentheses() {
        Expression::ObjectExpression(object) => object.span == literal,
        Expression::AssignmentExpression(assign)
            if assign.operator == AssignmentOperator::Assign =>
        {
            literal_at_end(&assign.right, literal)
        }
        _ => false,
    }
}

struct RequireBody<'s> {
    scoping: &'s Scoping,
    resolve: Resolve<'s>,
    param: SymbolId,
    record: SymbolId,
    literal: Span,
    caches: Vec<SymbolId>,
    cached: Vec<SymbolId>,
    dispatched: Span,
    allowed: FxHashSet<Span>,
    targets: FxHashSet<Span>,
    depth: u32,
    returns_exports: bool,
    stray: bool,
}

impl<'s> RequireBody<'s> {
    fn returns_record_exports(
        scoping: &'s Scoping,
        resolve: Resolve<'s>,
        shape: &Shape<'_>,
        record: &Record<'_>,
    ) -> bool {
        let Some(param) = shape.param else {
            return false;
        };
        let Some(caches) = record
            .caches
            .iter()
            .map(|cache| symbol_of(scoping, cache))
            .collect::<Option<Vec<_>>>()
        else {
            return false;
        };
        let dispatched = shape
            .dispatch
            .arguments
            .get(shape.offset)
            .and_then(Argument::as_expression)
            .filter(|argument| names(scoping, argument, record.symbol))
            .map(GetSpan::span);
        let (Some(dispatched), true) = (dispatched, dispatch_keyed_by(scoping, shape, param))
        else {
            return false;
        };
        let mut scan = RequireBody {
            scoping,
            resolve,
            param,
            record: record.symbol,
            literal: record.literal.span,
            caches,
            cached: Vec::new(),
            dispatched,
            allowed: FxHashSet::default(),
            targets: FxHashSet::default(),
            depth: 0,
            returns_exports: true,
            stray: false,
        };
        scan.note_cached(shape.body);
        scan.visit_function_body(shape.body);
        scan.returns_exports && !scan.stray
    }

    fn cache_slot(&self, expr: &Expression<'_>) -> Option<Span> {
        match expr.without_parentheses() {
            Expression::ComputedMemberExpression(member) => self.cache_member(member),
            _ => None,
        }
    }

    fn cache_member(&self, member: &ComputedMemberExpression<'_>) -> Option<Span> {
        let Expression::Identifier(cache) = member.object.without_parentheses() else {
            return None;
        };
        let keyed = symbol_of(self.scoping, cache)
            .is_some_and(|symbol| self.caches.contains(&symbol))
            && names(self.scoping, &member.expression, self.param);
        keyed.then_some(cache.span)
    }

    fn note_cached(&mut self, body: &FunctionBody<'_>) {
        for statement in &body.statements {
            let Statement::VariableDeclaration(decl) = statement else {
                continue;
            };
            for declarator in &decl.declarations {
                let (BindingPattern::BindingIdentifier(id), Some(init)) =
                    (&declarator.id, &declarator.init)
                else {
                    continue;
                };
                let Some(symbol) = id.symbol_id.get() else {
                    continue;
                };
                if let Some(cache) = self.cache_slot(init) {
                    if !crate::calls::agnostic::rebound(self.scoping, symbol) {
                        self.cached.push(symbol);
                        self.allowed.insert(cache);
                    }
                }
            }
        }
    }

    fn holder(&self, expr: &Expression<'_>) -> Option<SymbolId> {
        let Expression::Identifier(id) = expr.without_parentheses() else {
            return None;
        };
        symbol_of(self.scoping, id)
            .filter(|symbol| *symbol == self.record || self.cached.contains(symbol))
    }

    fn exports_read(&self, expr: &Expression<'_>) -> bool {
        last_value(expr)
            .as_member_expression()
            .is_some_and(|member| {
                self.holder(member.object()).is_some()
                    && key_name(member, self.resolve).as_deref() == Some(EXPORTS)
            })
    }

    fn guarded(&self, symbol: SymbolId) -> bool {
        symbol == self.record || self.cached.contains(&symbol) || self.caches.contains(&symbol)
    }
}

fn dispatch_keyed_by(scoping: &Scoping, shape: &Shape<'_>, param: SymbolId) -> bool {
    let Some(member) = shape
        .dispatch
        .callee
        .without_parentheses()
        .as_member_expression()
    else {
        return false;
    };
    let element = match (shape.offset, member) {
        (0, MemberExpression::ComputedMemberExpression(element)) => Some(&**element),
        (1, _) => match member.object().without_parentheses() {
            Expression::ComputedMemberExpression(element) => Some(&**element),
            _ => None,
        },
        _ => None,
    };
    element.is_some_and(|element| names(scoping, &element.expression, param))
}

impl<'a> VisitJs<'a> for RequireBody<'_> {
    fn visit_function(&mut self, it: &Function<'a>, flags: ScopeFlags) {
        self.depth += 1;
        walk_js::walk_function(self, it, flags);
        self.depth -= 1;
    }

    fn visit_arrow_function_expression(&mut self, it: &ArrowFunctionExpression<'a>) {
        self.depth += 1;
        walk_js::walk_arrow_function_expression(self, it);
        self.depth -= 1;
    }

    fn visit_return_statement(&mut self, it: &ReturnStatement<'a>) {
        if self.depth == 0 {
            self.returns_exports &= it
                .argument
                .as_ref()
                .is_some_and(|argument| self.exports_read(argument));
        }
        walk_js::walk_return_statement(self, it);
    }

    fn visit_assignment_expression(&mut self, it: &AssignmentExpression<'a>) {
        let creates =
            it.operator == AssignmentOperator::Assign && literal_at_end(&it.right, self.literal);
        if creates {
            match &it.left {
                AssignmentTarget::AssignmentTargetIdentifier(id)
                    if symbol_of(self.scoping, id) == Some(self.record) =>
                {
                    self.allowed.insert(id.span);
                }
                AssignmentTarget::ComputedMemberExpression(member) => {
                    if let Some(cache) = self.cache_member(member) {
                        self.allowed.insert(cache);
                    }
                }
                _ => {}
            }
        }
        walk_js::walk_assignment_expression(self, it);
    }

    fn visit_simple_assignment_target(&mut self, it: &SimpleAssignmentTarget<'a>) {
        if let Some(member) = it.as_member_expression() {
            self.targets.insert(member.span());
        }
        walk_js::walk_simple_assignment_target(self, it);
    }

    fn visit_unary_expression(&mut self, it: &UnaryExpression<'a>) {
        if it.operator == UnaryOperator::Delete {
            if let Some(member) = targeted_member(&it.argument) {
                self.targets.insert(member.span());
            }
        }
        walk_js::walk_unary_expression(self, it);
    }

    fn visit_member_expression(&mut self, it: &MemberExpression<'a>) {
        if let Expression::Identifier(id) = it.object().without_parentheses() {
            let held = self.holder(it.object()).is_some();
            let key = key_name(it, self.resolve);
            let written = self.targets.contains(&it.span());
            if held && key.is_some_and(|key| !(written && key == EXPORTS)) {
                self.allowed.insert(id.span);
            }
        }
        walk_js::walk_member_expression(self, it);
    }

    fn visit_binary_expression(&mut self, it: &BinaryExpression<'a>) {
        if it.operator.is_equality() {
            for side in [&it.left, &it.right] {
                if let Expression::Identifier(id) = side.without_parentheses() {
                    if symbol_of(self.scoping, id)
                        .is_some_and(|symbol| self.cached.contains(&symbol))
                    {
                        self.allowed.insert(id.span);
                    }
                }
            }
        }
        walk_js::walk_binary_expression(self, it);
    }

    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        let Some(symbol) = symbol_of(self.scoping, it) else {
            return;
        };
        if !self.guarded(symbol) {
            return;
        }
        let dispatched = symbol == self.record && it.span == self.dispatched;
        if !dispatched && !self.allowed.contains(&it.span) {
            self.stray = true;
        }
    }
}
