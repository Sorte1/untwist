use oxc_allocator::{TakeIn, Vec as AVec};
use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_span::{GetSpan, SPAN};
use oxc_syntax::symbol::SymbolId;
use untwist_core::pass::Cx;

use super::helpers::Sentinels;
use crate::bindings::resolved_symbol;

const MAX_DEPTH: u32 = 64;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Exit {
    Next,
    Skip,
    Stop,
}

fn exit(expr: &Expression<'_>, sentinels: &Sentinels, scoping: &Scoping) -> Option<Exit> {
    let Expression::Identifier(id) = expr.without_parentheses() else {
        return None;
    };
    let symbol = resolved_symbol(id, scoping)?;
    match symbol {
        s if s == sentinels.undefined => Some(Exit::Next),
        s if s == sentinels.skip => Some(Exit::Skip),
        s if s == sentinels.stop => Some(Exit::Stop),
        _ => None,
    }
}

fn names(expr: &Expression<'_>, symbol: SymbolId, scoping: &Scoping) -> bool {
    matches!(expr.without_parentheses(), Expression::Identifier(id) if resolved_symbol(id, scoping) == Some(symbol))
}

fn dispatch<'k, 'a>(
    call: &'k CallExpression<'a>,
    sentinels: &Sentinels,
    scoping: &Scoping,
) -> Option<(&'k Expression<'a>, &'k Expression<'a>)> {
    let Expression::ArrowFunctionExpression(arrow) = call.callee.without_parentheses() else {
        return None;
    };
    if call.optional || arrow.r#async || !arrow.is_expression() || call.arguments.len() != 1 {
        return None;
    }
    let [param] = arrow.params.items.as_slice() else {
        return None;
    };
    let BindingPattern::BindingIdentifier(id) = &param.pattern else {
        return None;
    };
    if arrow.params.rest.is_some() {
        return None;
    }
    let symbol = id.symbol_id.get()?;
    let Expression::ConditionalExpression(test) = arrow.get_expression()?.without_parentheses()
    else {
        return None;
    };
    let Expression::BinaryExpression(compare) = test.test.without_parentheses() else {
        return None;
    };
    let undefined = |e: &Expression<'_>| exit(e, sentinels, scoping) == Some(Exit::Next);
    let reads = |e: &Expression<'_>| names(e, symbol, scoping);
    let tested = compare.operator == BinaryOperator::StrictEquality
        && ((reads(&compare.left) && undefined(&compare.right))
            || (undefined(&compare.left) && reads(&compare.right)));
    if !tested || !reads(&test.alternate) {
        return None;
    }
    if scoping.get_resolved_reference_ids(symbol).len() != 2 {
        return None;
    }
    let argument = call.arguments[0].as_expression()?;
    Some((argument, &test.consequent))
}

pub(super) fn settles(expr: &Expression<'_>, sentinels: &Sentinels, scoping: &Scoping) -> bool {
    settles_at(expr, sentinels, scoping, 0)
}

fn settles_at(expr: &Expression<'_>, sentinels: &Sentinels, scoping: &Scoping, depth: u32) -> bool {
    if depth > MAX_DEPTH {
        return false;
    }
    if exit(expr, sentinels, scoping).is_some() {
        return true;
    }
    if sentinels.boxed && super::sites::boxed(expr).is_some() {
        return true;
    }
    let deeper = |e: &Expression<'_>| settles_at(e, sentinels, scoping, depth + 1);
    match expr.without_parentheses() {
        Expression::SequenceExpression(sequence) => sequence.expressions.last().is_some_and(deeper),
        Expression::ConditionalExpression(conditional) => {
            deeper(&conditional.consequent) && deeper(&conditional.alternate)
        }
        Expression::CallExpression(call) => dispatch(call, sentinels, scoping)
            .is_some_and(|(first, then)| deeper(first) && deeper(then)),
        _ => false,
    }
}

pub(super) struct Settle<'c, 'a, 'x> {
    pub(super) cx: &'c Cx<'a, 'x>,
    pub(super) sentinels: Sentinels,
}

fn stripped(mut expr: Expression<'_>) -> Expression<'_> {
    while let Expression::ParenthesizedExpression(paren) = expr {
        expr = paren.unbox().expression;
    }
    expr
}

impl<'a> Settle<'_, 'a, '_> {
    fn block(&self, statements: Vec<Statement<'a>>) -> Statement<'a> {
        Statement::new_block_statement(SPAN, AVec::from_iter_in(statements, self.cx), self.cx)
    }

    fn conditional(&self, conditional: ConditionalExpression<'a>, out: &mut Vec<Statement<'a>>) {
        let mut then = Vec::new();
        let mut otherwise = Vec::new();
        self.emit(conditional.consequent, &mut then);
        self.emit(conditional.alternate, &mut otherwise);
        let test = conditional.test;
        if then.is_empty() && otherwise.is_empty() {
            out.push(Statement::new_expression_statement(
                test.span(),
                test,
                self.cx,
            ));
            return;
        }
        if then.is_empty() {
            let negated =
                Expression::new_unary_expression(SPAN, UnaryOperator::LogicalNot, test, self.cx);
            out.push(Statement::new_if_statement(
                SPAN,
                negated,
                self.block(otherwise),
                None,
                self.cx,
            ));
            return;
        }
        let alternate = (!otherwise.is_empty()).then(|| self.block(otherwise));
        out.push(Statement::new_if_statement(
            SPAN,
            test,
            self.block(then),
            alternate,
            self.cx,
        ));
    }

    pub(super) fn emit(&self, expr: Expression<'a>, out: &mut Vec<Statement<'a>>) {
        match exit(&expr, &self.sentinels, self.cx.scoping()) {
            Some(Exit::Next) => return,
            Some(Exit::Skip) => {
                out.push(Statement::new_continue_statement(SPAN, None, self.cx));
                return;
            }
            Some(Exit::Stop) => {
                out.push(Statement::new_break_statement(SPAN, None, self.cx));
                return;
            }
            None => {}
        }
        if self.sentinels.boxed && super::sites::boxed(&expr).is_some() {
            if let Expression::ArrayExpression(mut array) = stripped(expr) {
                let value = array.elements[0].to_expression_mut().take_in(self.cx);
                out.push(Statement::new_return_statement(SPAN, Some(value), self.cx));
            }
            return;
        }
        match stripped(expr) {
            Expression::SequenceExpression(sequence) => {
                let mut expressions: Vec<_> = sequence.unbox().expressions.into_iter().collect();
                let last = expressions.pop();
                for effect in expressions {
                    out.push(Statement::new_expression_statement(
                        effect.span(),
                        effect,
                        self.cx,
                    ));
                }
                if let Some(last) = last {
                    self.emit(last, out);
                }
            }
            Expression::ConditionalExpression(conditional) => {
                self.conditional(conditional.unbox(), out);
            }
            Expression::CallExpression(mut call) => {
                let first = call.arguments[0].to_expression_mut().take_in(self.cx);
                let Expression::ArrowFunctionExpression(mut arrow) =
                    stripped(call.callee.take_in(self.cx))
                else {
                    return;
                };
                let Some(body) = arrow.get_expression_mut() else {
                    return;
                };
                let Expression::ConditionalExpression(test) = stripped(body.take_in(self.cx))
                else {
                    return;
                };
                self.emit(first, out);
                self.emit(test.unbox().consequent, out);
            }
            _ => {}
        }
    }
}
