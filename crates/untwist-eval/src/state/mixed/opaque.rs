use oxc_ast::ast::{Expression, Function, IdentifierReference, Statement, ThisExpression};
use oxc_syntax::scope::ScopeFlags;
use untwist_core::visit_js::{walk_js, VisitJs};

use crate::stack;

#[derive(Default)]
struct OwnCall {
    read: bool,
}

impl<'a> VisitJs<'a> for OwnCall {
    untwist_core::hooks!(
        visit_expression,
        visit_statement,
        visit_this_expression,
        visit_identifier_reference
    );

    fn visit_expression(&mut self, it: &Expression<'a>) {
        stack::maybe_grow_dyn(&mut || walk_js::walk_expression(self, it));
    }

    fn visit_statement(&mut self, it: &Statement<'a>) {
        stack::maybe_grow_dyn(&mut || walk_js::walk_statement(self, it));
    }

    fn visit_this_expression(&mut self, _it: &ThisExpression) {
        self.read = true;
    }

    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        self.read |= matches!(it.name.as_str(), "arguments" | "eval");
    }
}

pub(super) fn reads_its_call(function: &Function<'_>) -> bool {
    let mut own = OwnCall::default();
    walk_js::walk_function(&mut own, function, ScopeFlags::Function);
    own.read
}
