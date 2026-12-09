use oxc_ast::ast::*;
use oxc_ast_visit::{walk_js, VisitJs};
use oxc_syntax::scope::ScopeFlags;
use oxc_syntax::symbol::SymbolId;

use super::super::ast::Ctx;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Arg {
    Free,
    Named(SymbolId),
    Unknown,
}

#[derive(Default)]
struct OwnThis {
    depth: usize,
    found: bool,
}

impl<'a> VisitJs<'a> for OwnThis {
    fn visit_function(&mut self, it: &Function<'a>, flags: ScopeFlags) {
        self.depth += 1;
        walk_js::walk_function(self, it, flags);
        self.depth -= 1;
    }

    fn visit_this_expression(&mut self, _: &ThisExpression) {
        self.found |= self.depth == 0;
    }

    fn visit_super(&mut self, _: &Super) {
        self.found |= self.depth == 0;
    }
}

pub(super) fn ignores_this(function: &Function<'_>) -> bool {
    let Some(body) = &function.body else {
        return false;
    };
    let mut own = OwnThis::default();
    own.visit_function_body(body);
    !own.found
}

fn arg(expression: &Expression<'_>, cx: &Ctx<'_>) -> Arg {
    match expression.without_parentheses() {
        Expression::ArrowFunctionExpression(_) => Arg::Free,
        Expression::FunctionExpression(f) if ignores_this(f) => Arg::Free,
        Expression::FunctionExpression(_) => Arg::Unknown,
        other => cx.symbol(other).map_or(Arg::Unknown, Arg::Named),
    }
}

pub(super) fn site(arguments: &[Argument<'_>], cx: &Ctx<'_>) -> Vec<Arg> {
    arguments
        .iter()
        .map_while(|argument| argument.as_expression())
        .map(|expression| arg(expression, cx))
        .collect()
}
