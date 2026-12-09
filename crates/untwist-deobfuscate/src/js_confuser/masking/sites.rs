use oxc_ast::ast::*;
use oxc_span::Span;
use oxc_syntax::symbol::SymbolId;

use super::super::ast::Ctx;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Arg {
    Free,
    Function(Span),
    Named(SymbolId),
    Unknown,
}

fn arg(expression: &Expression<'_>, cx: &Ctx<'_>) -> Arg {
    match expression.without_parentheses() {
        Expression::ArrowFunctionExpression(_) => Arg::Free,
        Expression::FunctionExpression(f) => Arg::Function(f.span),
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
