use oxc_ast::ast::*;
use oxc_syntax::operator::UnaryOperator;
use oxc_syntax::scope::ScopeFlags;
use untwist_core::visit_js::{walk_js, VisitJs};

use super::flow::{Flow, Params, Source};
use super::paths::Paths;
use super::runs_its_own_text;

#[derive(Clone, Copy)]
pub(super) enum Mode<'k, 'a> {
    Carries,
    Mentions(Option<&'k Params<'a>>),
    Reader(&'k Params<'a>),
    Collect,
    Find,
}

pub(super) struct Scan<'k, 'a, 's> {
    pub(super) flow: &'k Flow<'a, 's>,
    pub(super) mode: Mode<'k, 'a>,
    pub(super) found: bool,
    pub(super) added: Flow<'a, 's>,
}

impl<'k, 'a, 's> Scan<'k, 'a, 's> {
    pub(super) fn new(flow: &'k Flow<'a, 's>, mode: Mode<'k, 'a>) -> Self {
        Self {
            flow,
            mode,
            found: false,
            added: Flow::new(None),
        }
    }

    fn opaque(&self) -> bool {
        matches!(self.mode, Mode::Carries | Mode::Mentions(_))
    }

    fn finding(&self) -> bool {
        matches!(self.mode, Mode::Find)
    }

    fn sink(&mut self, expression: Option<&Expression<'a>>) {
        if self.finding() {
            self.found |= expression.is_some_and(|expression| self.flow.carries(expression));
        }
    }

    fn find_call(&mut self, it: &CallExpression<'a>) {
        if self.found {
            return;
        }
        if let Some(read) = runs_its_own_text(it) {
            self.visit_expression(&it.callee);
            self.visit_expression(&read.callee);
            return walk_js::walk_arguments(self, &read.arguments);
        }
        if self.flow.source(it, None) == Some(Source::Sealed) || self.flow.carried(&it.arguments) {
            self.found = true;
            return;
        }
        walk_js::walk_call_expression(self, it);
    }

    fn carries_call(&mut self, it: &CallExpression<'a>) {
        if self.found || runs_its_own_text(it).is_some() {
            return;
        }
        if self.flow.source(it, None).is_some() {
            self.found = true;
            return;
        }
        walk_js::walk_call_expression(self, it);
    }

    fn reader_call(&mut self, it: &CallExpression<'a>, params: &Params<'a>) {
        if self.flow.source(it, Some(params)).is_some() {
            self.found = true;
            return;
        }
        walk_js::walk_call_expression(self, it);
    }
}

impl<'a> VisitJs<'a> for Scan<'_, 'a, '_> {
    untwist_core::hooks!(
        visit_expression,
        visit_function,
        visit_arrow_function_expression,
        visit_class,
        visit_identifier_reference,
        visit_unary_expression,
        visit_call_expression,
        visit_new_expression,
        visit_tagged_template_expression,
        visit_binary_expression,
        visit_if_statement,
        visit_while_statement,
        visit_do_while_statement,
        visit_for_statement,
        visit_conditional_expression,
        visit_logical_expression,
        visit_switch_statement,
        visit_return_statement,
        visit_throw_statement,
        visit_yield_expression,
        visit_assignment_expression,
        visit_variable_declarator,
        visit_object_property,
        visit_for_of_statement,
        visit_for_in_statement
    );

    fn visit_expression(&mut self, it: &Expression<'a>) {
        if let Mode::Mentions(params) = self.mode {
            if self.found {
                return;
            }
            if Paths::new(self.flow, params).own(it) {
                self.found = true;
                return;
            }
        }
        walk_js::walk_expression(self, it);
    }

    fn visit_function(&mut self, it: &Function<'a>, flags: ScopeFlags) {
        if self.opaque() {
            return;
        }
        if matches!(self.mode, Mode::Collect) {
            self.declared_function(it);
        }
        walk_js::walk_function(self, it, flags);
    }

    fn visit_arrow_function_expression(&mut self, it: &ArrowFunctionExpression<'a>) {
        if self.opaque() {
            return;
        }
        self.sink(it.get_expression());
        walk_js::walk_arrow_function_expression(self, it);
    }

    fn visit_class(&mut self, it: &Class<'a>) {
        if !matches!(self.mode, Mode::Carries) {
            walk_js::walk_class(self, it);
        }
    }

    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        if matches!(self.mode, Mode::Carries) {
            self.found |= self.flow.holds_content(it);
        }
    }

    fn visit_unary_expression(&mut self, it: &UnaryExpression<'a>) {
        if matches!(self.mode, Mode::Carries) && it.operator == UnaryOperator::Typeof {
            return;
        }
        if it.operator == UnaryOperator::LogicalNot {
            self.sink(Some(&it.argument));
        }
        walk_js::walk_unary_expression(self, it);
    }

    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        match self.mode {
            Mode::Find => self.find_call(it),
            Mode::Carries => self.carries_call(it),
            Mode::Reader(params) => self.reader_call(it, params),
            Mode::Collect => {
                self.callbacks(it);
                walk_js::walk_call_expression(self, it);
            }
            Mode::Mentions(_) => walk_js::walk_call_expression(self, it),
        }
    }

    fn visit_new_expression(&mut self, it: &NewExpression<'a>) {
        if self.finding() {
            self.found |= self.flow.carried(&it.arguments);
        }
        walk_js::walk_new_expression(self, it);
    }

    fn visit_tagged_template_expression(&mut self, it: &TaggedTemplateExpression<'a>) {
        if self.finding() {
            self.found |= it
                .quasi
                .expressions
                .iter()
                .any(|expression| self.flow.carries(expression));
        }
        walk_js::walk_tagged_template_expression(self, it);
    }

    fn visit_binary_expression(&mut self, it: &BinaryExpression<'a>) {
        if it.operator.is_equality() || it.operator.is_compare() {
            self.sink(Some(&it.left));
            self.sink(Some(&it.right));
        }
        walk_js::walk_binary_expression(self, it);
    }

    fn visit_if_statement(&mut self, it: &IfStatement<'a>) {
        self.sink(Some(&it.test));
        walk_js::walk_if_statement(self, it);
    }

    fn visit_while_statement(&mut self, it: &WhileStatement<'a>) {
        self.sink(Some(&it.test));
        walk_js::walk_while_statement(self, it);
    }

    fn visit_do_while_statement(&mut self, it: &DoWhileStatement<'a>) {
        self.sink(Some(&it.test));
        walk_js::walk_do_while_statement(self, it);
    }

    fn visit_for_statement(&mut self, it: &ForStatement<'a>) {
        self.sink(it.test.as_ref());
        walk_js::walk_for_statement(self, it);
    }

    fn visit_conditional_expression(&mut self, it: &ConditionalExpression<'a>) {
        self.sink(Some(&it.test));
        walk_js::walk_conditional_expression(self, it);
    }

    fn visit_logical_expression(&mut self, it: &LogicalExpression<'a>) {
        self.sink(Some(&it.left));
        walk_js::walk_logical_expression(self, it);
    }

    fn visit_switch_statement(&mut self, it: &SwitchStatement<'a>) {
        self.sink(Some(&it.discriminant));
        for case in &it.cases {
            self.sink(case.test.as_ref());
        }
        walk_js::walk_switch_statement(self, it);
    }

    fn visit_return_statement(&mut self, it: &ReturnStatement<'a>) {
        self.sink(it.argument.as_ref());
        walk_js::walk_return_statement(self, it);
    }

    fn visit_throw_statement(&mut self, it: &ThrowStatement<'a>) {
        self.sink(Some(&it.argument));
        walk_js::walk_throw_statement(self, it);
    }

    fn visit_yield_expression(&mut self, it: &YieldExpression<'a>) {
        self.sink(it.argument.as_ref());
        walk_js::walk_yield_expression(self, it);
    }

    fn visit_assignment_expression(&mut self, it: &AssignmentExpression<'a>) {
        match self.mode {
            Mode::Find if it.left.as_member_expression().is_some() => self.sink(Some(&it.right)),
            Mode::Collect => self.assigned(it),
            _ => {}
        }
        walk_js::walk_assignment_expression(self, it);
    }

    fn visit_variable_declarator(&mut self, it: &VariableDeclarator<'a>) {
        if let (Mode::Collect, Some(init)) = (self.mode, &it.init) {
            self.pattern(&it.id, init);
        }
        walk_js::walk_variable_declarator(self, it);
    }

    fn visit_object_property(&mut self, it: &ObjectProperty<'a>) {
        if matches!(self.mode, Mode::Collect) {
            self.object_property(it);
        }
        walk_js::walk_object_property(self, it);
    }

    fn visit_for_of_statement(&mut self, it: &ForOfStatement<'a>) {
        if matches!(self.mode, Mode::Collect) {
            self.loop_left(&it.left, &it.right);
        }
        walk_js::walk_for_of_statement(self, it);
    }

    fn visit_for_in_statement(&mut self, it: &ForInStatement<'a>) {
        if matches!(self.mode, Mode::Collect) {
            self.loop_left(&it.left, &it.right);
        }
        walk_js::walk_for_in_statement(self, it);
    }
}
