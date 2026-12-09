use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_syntax::symbol::SymbolId;
use untwist_core::visit_js::{walk_js, VisitJs};

use super::chain::path_of;
use super::iterate::unsequenced;

pub struct Escapes<'s> {
    root: SymbolId,
    scoping: &'s Scoping,
    pub paths: Vec<String>,
}

impl<'s> Escapes<'s> {
    pub fn new(root: SymbolId, scoping: &'s Scoping) -> Self {
        Escapes {
            root,
            scoping,
            paths: Vec::new(),
        }
    }

    fn is_path(&self, expression: &Expression<'_>) -> bool {
        unsequenced(expression)
            .is_some_and(|inner| path_of(inner, self.root, self.scoping).is_some())
    }

    fn visit_arguments(&mut self, arguments: &[Argument<'_>]) {
        for argument in arguments {
            self.visit_argument(argument);
        }
    }
}

impl<'a> VisitJs<'a> for Escapes<'_> {
    untwist_core::hooks!(
        visit_expression,
        visit_call_expression,
        visit_new_expression,
        visit_assignment_expression,
    );

    fn visit_expression(&mut self, it: &Expression<'a>) {
        if let Some(path) = path_of(it, self.root, self.scoping) {
            self.paths.push(path);
            return;
        }
        walk_js::walk_expression(self, it);
    }

    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        if self.is_path(&it.callee) {
            self.visit_arguments(&it.arguments);
            return;
        }
        walk_js::walk_call_expression(self, it);
    }

    fn visit_new_expression(&mut self, it: &NewExpression<'a>) {
        if self.is_path(&it.callee) {
            self.visit_arguments(&it.arguments);
            return;
        }
        walk_js::walk_new_expression(self, it);
    }

    fn visit_assignment_expression(&mut self, it: &AssignmentExpression<'a>) {
        let written = match &it.left {
            AssignmentTarget::StaticMemberExpression(member) => {
                path_of(&member.object, self.root, self.scoping).is_some()
            }
            _ => false,
        };
        if written {
            self.visit_expression(&it.right);
            return;
        }
        walk_js::walk_assignment_expression(self, it);
    }
}
