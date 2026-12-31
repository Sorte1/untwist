use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_str::Ident;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};
use untwist_core::ast_util::global::is_global_reference;
use untwist_core::ast_util::inline::is_plain_function;
use untwist_core::ast_util::naming_slot::without_unnamed;
use untwist_core::ast_util::prop::member_parts;
use untwist_core::visit_js::{walk_js, VisitJs};

use crate::bindings::{reference_symbol, resolved_symbol};
use crate::init_order::constant_written;

const HOST_METHODS: [&str; 6] = [
    "charCodeAt",
    "fromCharCode",
    "indexOf",
    "replace",
    "slice",
    "split",
];
const CONVERSIONS: [&str; 2] = ["toString", "valueOf"];

fn simple_params(params: &FormalParameters<'_>) -> Option<Vec<SymbolId>> {
    if params.rest.is_some() {
        return None;
    }
    params
        .items
        .iter()
        .map(|item| match &item.pattern {
            BindingPattern::BindingIdentifier(id) if item.initializer.is_none() => {
                id.symbol_id.get()
            }
            _ => None,
        })
        .collect()
}

fn plain_function<'k, 'a>(
    expr: &'k Expression<'a>,
) -> Option<(Vec<SymbolId>, &'k FunctionBody<'a>)> {
    match without_unnamed(expr.without_parentheses()).without_parentheses() {
        Expression::FunctionExpression(function)
            if function.id.is_none() && is_plain_function(function) =>
        {
            Some((simple_params(&function.params)?, function.body.as_deref()?))
        }
        Expression::ArrowFunctionExpression(arrow) if !arrow.r#async => match &arrow.body {
            ArrowFunctionBody::FunctionBody(body) => Some((simple_params(&arrow.params)?, &**body)),
            _ => None,
        },
        _ => None,
    }
}

#[derive(Default)]
struct Locals {
    symbols: FxHashSet<SymbolId>,
    functions: FxHashMap<SymbolId, Vec<SymbolId>>,
    results: FxHashSet<SymbolId>,
}

fn names_a_host_method(call: &CallExpression<'_>) -> bool {
    member_parts(call.callee.without_parentheses())
        .is_some_and(|(_, name)| HOST_METHODS.contains(&name.as_ref()))
}

fn is_host_result(expr: &Expression<'_>) -> bool {
    matches!(expr.without_parentheses(), Expression::CallExpression(call) if names_a_host_method(call))
}

impl<'a> VisitJs<'a> for Locals {
    untwist_core::hooks!(visit_binding_identifier, visit_variable_declarator);

    fn visit_binding_identifier(&mut self, it: &BindingIdentifier<'a>) {
        self.symbols.extend(it.symbol_id.get());
    }

    fn visit_variable_declarator(&mut self, it: &VariableDeclarator<'a>) {
        if let (BindingPattern::BindingIdentifier(id), Some(init)) = (&it.id, &it.init) {
            let params = plain_function(init).map(|(params, _)| params);
            self.functions.extend(id.symbol_id.get().zip(params));
            self.results
                .extend(id.symbol_id.get().filter(|_| is_host_result(init)));
        }
        walk_js::walk_variable_declarator(self, it);
    }
}

struct Judge<'k> {
    scoping: &'k Scoping,
    locals: Locals,
    foreign: FxHashSet<SymbolId>,
    returns_foreign: bool,
    is_refused: bool,
}

impl Judge<'_> {
    fn local_function(&self, callee: &Expression<'_>) -> Option<&Vec<SymbolId>> {
        self.locals
            .functions
            .get(&reference_symbol(callee, self.scoping)?)
    }

    fn identifier_is_foreign(&self, id: &IdentifierReference<'_>) -> bool {
        match resolved_symbol(id, self.scoping) {
            Some(symbol) => {
                self.foreign.contains(&symbol) || self.locals.functions.contains_key(&symbol)
            }
            None => id.name != "undefined",
        }
    }

    fn call_is_foreign(&self, call: &CallExpression<'_>) -> bool {
        if self.local_function(&call.callee).is_some() {
            return self.returns_foreign;
        }
        member_parts(call.callee.without_parentheses())
            .is_none_or(|(receiver, _)| self.is_foreign(receiver))
    }

    fn is_foreign(&self, expr: &Expression<'_>) -> bool {
        match expr.without_parentheses() {
            literal if literal.is_literal() => false,
            Expression::UnaryExpression(_)
            | Expression::BinaryExpression(_)
            | Expression::UpdateExpression(_)
            | Expression::NewExpression(_) => false,
            Expression::Identifier(id) => self.identifier_is_foreign(id),
            Expression::LogicalExpression(it) => {
                self.is_foreign(&it.left) || self.is_foreign(&it.right)
            }
            Expression::ConditionalExpression(it) => {
                self.is_foreign(&it.consequent) || self.is_foreign(&it.alternate)
            }
            Expression::ArrayExpression(it) => it.elements.iter().any(|element| {
                element
                    .as_expression()
                    .is_none_or(|value| self.is_foreign(value))
            }),
            Expression::StaticMemberExpression(it) => self.is_foreign(&it.object),
            Expression::ComputedMemberExpression(it) => self.is_foreign(&it.object),
            Expression::CallExpression(it) => self.call_is_foreign(it),
            _ => true,
        }
    }

    fn refuse_unless(&mut self, is_allowed: bool) {
        self.is_refused |= !is_allowed;
    }

    fn flow(&mut self, value: &Expression<'_>, symbol: SymbolId) {
        if self.is_foreign(value) {
            self.foreign.insert(symbol);
        }
    }

    fn arguments_are_own(&self, arguments: &[Argument<'_>]) -> bool {
        arguments.iter().all(|argument| {
            argument
                .as_expression()
                .is_some_and(|value| !self.is_foreign(value))
        })
    }

    fn calls_a_host_method(&self, call: &CallExpression<'_>) -> bool {
        names_a_host_method(call) && self.arguments_are_own(&call.arguments)
    }

    fn holds_no_function(&self, value: &Expression<'_>) -> bool {
        match value.without_parentheses() {
            literal if literal.is_literal() => true,
            Expression::UnaryExpression(_)
            | Expression::BinaryExpression(_)
            | Expression::UpdateExpression(_) => true,
            Expression::Identifier(id) => resolved_symbol(id, self.scoping).is_some_and(|symbol| {
                self.locals.results.contains(&symbol) && never_written(self.scoping, symbol)
            }),
            other => is_host_result(other),
        }
    }

    fn judge_target(&mut self, it: &AssignmentExpression<'_>) {
        let local = match &it.left {
            AssignmentTarget::AssignmentTargetIdentifier(id) => resolved_symbol(id, self.scoping),
            AssignmentTarget::ComputedMemberExpression(member)
                if !member.expression.is_literal() =>
            {
                None
            }
            _ => return self.refuse_unless(false),
        };
        match local {
            Some(symbol) => self.flow(&it.right, symbol),
            None => {
                self.refuse_unless(!self.is_foreign(&it.right) && self.holds_no_function(&it.right))
            }
        }
    }

    fn judge_expression(&mut self, it: &Expression<'_>) {
        match it {
            literal if literal.is_literal() => {}
            Expression::ThisExpression(_)
            | Expression::ParenthesizedExpression(_)
            | Expression::LogicalExpression(_)
            | Expression::ConditionalExpression(_)
            | Expression::ArrayExpression(_)
            | Expression::StaticMemberExpression(_)
            | Expression::ComputedMemberExpression(_)
            | Expression::Identifier(_)
            | Expression::CallExpression(_)
            | Expression::AssignmentExpression(_)
            | Expression::UpdateExpression(_)
            | Expression::UnaryExpression(_) => {}
            Expression::BinaryExpression(it) => self.refuse_unless(!it.operator.is_relational()),
            Expression::NewExpression(it) => {
                let is_regexp = matches!(it.callee.without_parentheses(),
                    Expression::Identifier(id) if id.name == "RegExp"
                        && resolved_symbol(id, self.scoping).is_none());
                self.refuse_unless(is_regexp && self.arguments_are_own(&it.arguments));
            }
            _ => self.is_refused = true,
        }
    }
}

impl<'a> VisitJs<'a> for Judge<'_> {
    untwist_core::hooks!(
        visit_statement,
        visit_expression,
        visit_identifier_reference,
        visit_variable_declarator,
        visit_assignment_expression,
        visit_call_expression,
        visit_return_statement,
    );

    fn visit_statement(&mut self, it: &Statement<'a>) {
        let is_allowed = match it {
            Statement::VariableDeclaration(declaration) => !declaration.kind.is_using(),
            Statement::ExpressionStatement(_)
            | Statement::IfStatement(_)
            | Statement::ForStatement(_)
            | Statement::ForInStatement(_)
            | Statement::ReturnStatement(_)
            | Statement::BreakStatement(_)
            | Statement::ContinueStatement(_)
            | Statement::BlockStatement(_)
            | Statement::EmptyStatement(_) => true,
            _ => false,
        };
        self.refuse_unless(is_allowed);
        if !self.is_refused {
            walk_js::walk_statement(self, it);
        }
    }

    fn visit_expression(&mut self, it: &Expression<'a>) {
        self.judge_expression(it);
        if !self.is_refused {
            walk_js::walk_expression(self, it);
        }
    }

    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        let is_known = match resolved_symbol(it, self.scoping) {
            Some(symbol) => self.locals.symbols.contains(&symbol),
            None => is_global_reference(self.scoping, it),
        };
        self.refuse_unless(is_known);
    }

    fn visit_variable_declarator(&mut self, it: &VariableDeclarator<'a>) {
        let BindingPattern::BindingIdentifier(id) = &it.id else {
            return self.refuse_unless(false);
        };
        let (Some(symbol), Some(init)) = (id.symbol_id.get(), &it.init) else {
            return;
        };
        if self.locals.functions.contains_key(&symbol) {
            self.refuse_unless(never_written(self.scoping, symbol));
            if let Some((_, body)) = plain_function(init) {
                self.visit_function_body(body);
            }
            return;
        }
        self.flow(init, symbol);
        self.visit_expression(init);
    }

    fn visit_assignment_expression(&mut self, it: &AssignmentExpression<'a>) {
        self.judge_target(it);
        walk_js::walk_assignment_expression(self, it);
    }

    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        self.refuse_unless(!it.optional && !it.arguments.iter().any(Argument::is_spread));
        if let Some(params) = self.local_function(&it.callee).cloned() {
            for (param, value) in params.into_iter().zip(&it.arguments) {
                if let Some(value) = value.as_expression() {
                    self.flow(value, param);
                }
            }
        } else {
            self.refuse_unless(self.calls_a_host_method(it));
        }
        walk_js::walk_call_expression(self, it);
    }

    fn visit_return_statement(&mut self, it: &ReturnStatement<'a>) {
        self.returns_foreign |= it
            .argument
            .as_ref()
            .is_some_and(|value| self.is_foreign(value));
        walk_js::walk_return_statement(self, it);
    }
}

fn shadows_a_host_method(scoping: &Scoping) -> bool {
    HOST_METHODS
        .iter()
        .chain(&CONVERSIONS)
        .any(|name| scoping.get_root_binding(Ident::from(*name)).is_some())
}

pub(crate) fn never_written(scoping: &Scoping, symbol: SymbolId) -> bool {
    untwist_core::semantic::is_constant_binding(scoping, symbol)
        && !constant_written(scoping, symbol)
        && scoping.symbol_redeclarations(symbol).is_empty()
}

pub(crate) fn calls_only_its_own_code(callback: &Expression<'_>, scoping: &Scoping) -> bool {
    let Some((params, body)) = plain_function(callback) else {
        return false;
    };
    if !params.is_empty() || shadows_a_host_method(scoping) {
        return false;
    }
    let mut locals = Locals::default();
    locals.visit_function_body(body);
    let mut judge = Judge {
        scoping,
        locals,
        foreign: FxHashSet::default(),
        returns_foreign: false,
        is_refused: false,
    };
    loop {
        let known = (judge.foreign.len(), judge.returns_foreign);
        judge.visit_function_body(body);
        if judge.is_refused || known == (judge.foreign.len(), judge.returns_foreign) {
            return !judge.is_refused;
        }
    }
}
