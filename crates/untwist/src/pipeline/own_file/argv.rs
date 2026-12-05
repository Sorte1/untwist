use oxc_ast::ast::*;
use untwist_core::visit_js::{walk_js, VisitJs};

use super::flow::Flow;
use super::paths::Paths;

pub(super) struct Uses<'k, 'a, 's> {
    paths: Paths<'k, 'a, 's>,
    pub(super) found: bool,
}

impl<'k, 'a, 's> Uses<'k, 'a, 's> {
    pub(super) fn new(flow: &'k Flow<'a, 's>) -> Self {
        Self {
            paths: Paths::new(flow, None),
            found: false,
        }
    }
}

impl<'a> VisitJs<'a> for Uses<'_, 'a, '_> {
    untwist_core::hooks!(
        visit_expression,
        visit_variable_declarator,
        visit_assignment_expression
    );

    fn visit_expression(&mut self, it: &Expression<'a>) {
        if self.found {
            return;
        }
        if self.paths.settled_argv(it) {
            if let Expression::CallExpression(call) = it.without_parentheses() {
                walk_js::walk_arguments(self, &call.arguments);
            }
            return;
        }
        if self.paths.argv(it) {
            self.found = true;
            return;
        }
        walk_js::walk_expression(self, it);
    }

    fn visit_variable_declarator(&mut self, it: &VariableDeclarator<'a>) {
        match &it.init {
            Some(init) if self.paths.aliases_argv(&it.id, init) => {
                self.visit_binding_pattern(&it.id)
            }
            _ => walk_js::walk_variable_declarator(self, it),
        }
    }

    fn visit_assignment_expression(&mut self, it: &AssignmentExpression<'a>) {
        let alias = it.operator == oxc_syntax::operator::AssignmentOperator::Assign
            && matches!(it.left, AssignmentTarget::AssignmentTargetIdentifier(_))
            && self.paths.argv(&it.right);
        if !alias {
            walk_js::walk_assignment_expression(self, it);
        }
    }
}
