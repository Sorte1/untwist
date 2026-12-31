use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_str::Ident;
use oxc_syntax::operator::{AssignmentOperator, BinaryOperator, UnaryOperator};
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};
use untwist_core::ast_util::global::is_global_reference;
use untwist_core::ast_util::inline::is_plain_function;
use untwist_core::ast_util::matcher::call_parts;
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
const GLOBAL_OBJECT_TEXT: &str = "return (function() {}.constructor(\"return this\")( ));";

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

fn function_params(expr: &Expression<'_>) -> Option<Vec<SymbolId>> {
    match without_unnamed(expr.without_parentheses()).without_parentheses() {
        Expression::FunctionExpression(function)
            if function.id.is_none() && is_plain_function(function) =>
        {
            simple_params(&function.params)
        }
        Expression::ArrowFunctionExpression(arrow) if !arrow.r#async => {
            simple_params(&arrow.params)
        }
        _ => None,
    }
}

#[derive(Default)]
struct Locals {
    symbols: FxHashSet<SymbolId>,
    functions: FxHashMap<SymbolId, Vec<SymbolId>>,
}

impl<'a> VisitJs<'a> for Locals {
    untwist_core::hooks!(visit_binding_identifier, visit_variable_declarator);

    fn visit_binding_identifier(&mut self, it: &BindingIdentifier<'a>) {
        self.symbols.extend(it.symbol_id.get());
    }

    fn visit_variable_declarator(&mut self, it: &VariableDeclarator<'a>) {
        if let (BindingPattern::BindingIdentifier(id), Some(init)) = (&it.id, &it.init) {
            self.functions
                .extend(id.symbol_id.get().zip(function_params(init)));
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

    fn is_global(&self, expr: &Expression<'_>, name: &str) -> bool {
        matches!(expr.without_parentheses(), Expression::Identifier(id)
            if id.name == name && is_global_reference(self.scoping, id))
    }

    fn makes_the_global_getter(&self, expr: &Expression<'_>) -> bool {
        let Some((callee, arguments)) = call_parts(expr.without_parentheses()) else {
            return false;
        };
        self.is_global(callee, "Function")
            && matches!(arguments.as_slice(), [Argument::StringLiteral(text)]
                if text.value == GLOBAL_OBJECT_TEXT)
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
            Expression::StringLiteral(_)
            | Expression::NumericLiteral(_)
            | Expression::BooleanLiteral(_)
            | Expression::NullLiteral(_)
            | Expression::RegExpLiteral(_)
            | Expression::UnaryExpression(_)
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

    fn judge_local_call(&mut self, params: &[SymbolId], arguments: &[Argument<'_>]) {
        for (index, argument) in arguments.iter().enumerate() {
            match (argument.as_expression(), params.get(index)) {
                (Some(value), Some(param)) => self.flow(value, *param),
                (Some(_), None) => {}
                (None, _) => self.is_refused = true,
            }
        }
    }

    fn calls_a_host_method(&self, call: &CallExpression<'_>) -> bool {
        let names_one = member_parts(call.callee.without_parentheses())
            .is_some_and(|(_, name)| HOST_METHODS.contains(&name.as_ref()));
        names_one && self.arguments_are_own(&call.arguments)
    }

    fn gets_the_global_object(&self, call: &CallExpression<'_>) -> bool {
        call.arguments.is_empty() && self.makes_the_global_getter(&call.callee)
    }

    fn judge_target(&mut self, it: &AssignmentExpression<'_>) {
        if it.operator.is_logical() {
            self.is_refused = true;
            return;
        }
        let is_plain = it.operator == AssignmentOperator::Assign;
        match &it.left {
            AssignmentTarget::AssignmentTargetIdentifier(id) => {
                let Some(symbol) = resolved_symbol(id, self.scoping) else {
                    self.is_refused = true;
                    return;
                };
                if is_plain {
                    self.flow(&it.right, symbol);
                }
            }
            AssignmentTarget::StaticMemberExpression(_)
            | AssignmentTarget::ComputedMemberExpression(_) => {
                self.refuse_unless(is_plain && !self.is_foreign(&it.right));
            }
            _ => self.is_refused = true,
        }
    }

    fn judge_operator(&mut self, operator: BinaryOperator) {
        self.refuse_unless(!matches!(
            operator,
            BinaryOperator::Instanceof | BinaryOperator::In
        ));
    }

    fn judge_expression(&mut self, it: &Expression<'_>) {
        match it {
            Expression::StringLiteral(_)
            | Expression::NumericLiteral(_)
            | Expression::BooleanLiteral(_)
            | Expression::NullLiteral(_)
            | Expression::RegExpLiteral(_)
            | Expression::ThisExpression(_)
            | Expression::ParenthesizedExpression(_)
            | Expression::LogicalExpression(_)
            | Expression::ConditionalExpression(_)
            | Expression::ArrayExpression(_)
            | Expression::StaticMemberExpression(_)
            | Expression::ComputedMemberExpression(_)
            | Expression::Identifier(_)
            | Expression::CallExpression(_)
            | Expression::AssignmentExpression(_) => {}
            Expression::UnaryExpression(it) => {
                self.refuse_unless(it.operator != UnaryOperator::Delete);
            }
            Expression::BinaryExpression(it) => self.judge_operator(it.operator),
            Expression::UpdateExpression(it) => {
                let is_local = matches!(&it.argument,
                    SimpleAssignmentTarget::AssignmentTargetIdentifier(id)
                        if resolved_symbol(id, self.scoping).is_some());
                self.refuse_unless(is_local);
            }
            Expression::NewExpression(it) => {
                let is_regexp = self.is_global(&it.callee, "RegExp");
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
        visit_binding_pattern,
        visit_variable_declarator,
        visit_assignment_expression,
        visit_call_expression,
        visit_return_statement,
        visit_for_in_statement,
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
            | Statement::TryStatement(_)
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

    fn visit_binding_pattern(&mut self, it: &BindingPattern<'a>) {
        self.refuse_unless(matches!(it, BindingPattern::BindingIdentifier(_)));
    }

    fn visit_variable_declarator(&mut self, it: &VariableDeclarator<'a>) {
        self.visit_binding_pattern(&it.id);
        let (BindingPattern::BindingIdentifier(id), Some(init)) = (&it.id, &it.init) else {
            return;
        };
        let Some(symbol) = id.symbol_id.get() else {
            self.is_refused = true;
            return;
        };
        if !self.locals.functions.contains_key(&symbol) {
            self.flow(init, symbol);
            self.visit_expression(init);
            return;
        }
        let is_sole = self.scoping.symbol_redeclarations(symbol).is_empty()
            && self
                .scoping
                .get_resolved_references(symbol)
                .all(|reference| !reference.is_write());
        self.refuse_unless(is_sole);
        self.function_body(init);
    }

    fn visit_assignment_expression(&mut self, it: &AssignmentExpression<'a>) {
        self.judge_target(it);
        walk_js::walk_assignment_expression(self, it);
    }

    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        if it.optional {
            self.is_refused = true;
            return;
        }
        if let Some(params) = self.local_function(&it.callee).cloned() {
            self.judge_local_call(&params, &it.arguments);
        } else if self.gets_the_global_object(it) {
            return;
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

    fn visit_for_in_statement(&mut self, it: &ForInStatement<'a>) {
        self.refuse_unless(matches!(&it.left, ForStatementLeft::VariableDeclaration(_)));
        walk_js::walk_for_in_statement(self, it);
    }
}

impl<'a> Judge<'_> {
    fn function_body(&mut self, function: &Expression<'a>) {
        match without_unnamed(function.without_parentheses()).without_parentheses() {
            Expression::FunctionExpression(function) => {
                if let Some(body) = &function.body {
                    self.visit_function_body(body);
                }
            }
            Expression::ArrowFunctionExpression(arrow) => match &arrow.body {
                ArrowFunctionBody::FunctionBody(body) => self.visit_function_body(body),
                _ => self.is_refused = true,
            },
            _ => self.is_refused = true,
        }
    }

    fn facts(&self) -> (usize, bool) {
        (self.foreign.len(), self.returns_foreign)
    }
}

pub(crate) fn shadows_a_host_method(scoping: &Scoping) -> bool {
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
    if function_params(callback).is_none_or(|params| !params.is_empty())
        || shadows_a_host_method(scoping)
    {
        return false;
    }
    let mut locals = Locals::default();
    locals.visit_expression(callback);
    let mut judge = Judge {
        scoping,
        locals,
        foreign: FxHashSet::default(),
        returns_foreign: false,
        is_refused: false,
    };
    loop {
        let known = judge.facts();
        judge.function_body(callback);
        if judge.is_refused || judge.facts() == known {
            return !judge.is_refused;
        }
    }
}
