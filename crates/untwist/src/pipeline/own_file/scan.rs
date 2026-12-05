use oxc_ast::ast::*;
use oxc_syntax::operator::UnaryOperator;
use oxc_syntax::scope::ScopeFlags;
use untwist_core::visit_js::{walk_js, VisitJs};

use super::flow::{Flow, Params};
use super::paths::Paths;

fn covered_by_parts(expression: &Expression<'_>) -> bool {
    matches!(
        expression,
        Expression::LogicalExpression(_)
            | Expression::ConditionalExpression(_)
            | Expression::SequenceExpression(_)
            | Expression::AwaitExpression(_)
            | Expression::AssignmentExpression(_)
            | Expression::BinaryExpression(_)
            | Expression::TemplateLiteral(_)
            | Expression::ParenthesizedExpression(_)
    )
}

#[derive(Clone, Copy)]
pub(super) enum Mode<'k, 'a> {
    Carries,
    Mentions(Option<&'k Params<'a>>),
    Reader(&'k Params<'a>),
    Collect,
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

    fn carries_call(&mut self, it: &CallExpression<'a>) {
        if self.found || self.flow.runs_its_own_text(it).is_some() {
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
        visit_assignment_expression,
        visit_variable_declarator,
        visit_object_property,
        visit_for_of_statement,
        visit_for_in_statement,
        visit_import_declaration
    );

    fn visit_expression(&mut self, it: &Expression<'a>) {
        if let Mode::Mentions(params) = self.mode {
            if self.found {
                return;
            }
            if !covered_by_parts(it) && Paths::new(self.flow, params).own(it) {
                self.found = true;
                return;
            }
            if let (None, Expression::Identifier(id)) = (params, it.without_parentheses()) {
                if self.flow.named.contains(&self.flow.read(id)) {
                    self.found = true;
                    return;
                }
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
        walk_js::walk_unary_expression(self, it);
    }

    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        match self.mode {
            Mode::Carries => self.carries_call(it),
            Mode::Reader(params) => self.reader_call(it, params),
            Mode::Collect => {
                self.callbacks(it);
                walk_js::walk_call_expression(self, it);
            }
            Mode::Mentions(_) => walk_js::walk_call_expression(self, it),
        }
    }

    fn visit_assignment_expression(&mut self, it: &AssignmentExpression<'a>) {
        if matches!(self.mode, Mode::Collect) {
            self.assigned(it);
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

    fn visit_import_declaration(&mut self, it: &ImportDeclaration<'a>) {
        if matches!(self.mode, Mode::Collect) {
            self.imported(it);
        }
        walk_js::walk_import_declaration(self, it);
    }
}
