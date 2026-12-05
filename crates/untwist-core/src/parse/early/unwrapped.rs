use std::cell::Cell;

use oxc_allocator::Allocator;
use oxc_ast::ast::*;
use oxc_ast::builder::AstBuilder;
use oxc_ast_visit::{walk_js_mut, VisitJsMut};
use oxc_syntax::scope::{ScopeFlags, ScopeId};

struct Unwrap<'a> {
    builder: AstBuilder<'a>,
}

impl<'a> Unwrap<'a> {
    fn unwrap(&self, expr: &mut Expression<'a>) {
        while let Expression::ParenthesizedExpression(paren) = expr {
            let span = paren.span;
            let placeholder = Expression::new_number_0(span, &self.builder);
            let Expression::ParenthesizedExpression(paren) = std::mem::replace(expr, placeholder)
            else {
                return;
            };
            *expr = paren.unbox().expression;
        }
    }
}

impl<'a> VisitJsMut<'a> for Unwrap<'a> {
    fn enter_scope(&mut self, _: ScopeFlags, scope_id: &Cell<Option<ScopeId>>) {
        scope_id.set(None);
    }

    fn visit_expression(&mut self, it: &mut Expression<'a>) {
        self.unwrap(it);
        walk_js_mut::walk_expression(self, it);
    }

    fn visit_binding_identifier(&mut self, it: &mut BindingIdentifier<'a>) {
        it.symbol_id.set(None);
    }

    fn visit_identifier_reference(&mut self, it: &mut IdentifierReference<'a>) {
        it.reference_id.set(None);
    }
}

pub(super) fn unwrap_parens<'a>(alloc: &'a Allocator, program: &mut Program<'a>) {
    let mut unwrap = Unwrap {
        builder: AstBuilder::new(alloc),
    };
    unwrap.visit_program(program);
}
