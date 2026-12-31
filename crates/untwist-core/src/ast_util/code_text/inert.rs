use oxc_allocator::Allocator;
use oxc_ast::ast::{Argument, CallExpression, Expression};
use oxc_ast::AstKind;
use oxc_span::Span;

use super::{literal_text, CONSTRUCTOR};
use crate::parse::{has_error, parse_program};
use crate::visit_js::VisitJs;

const LONGEST_READ: usize = 256;

struct Inert {
    is_inert: bool,
    asked: Option<Span>,
}

fn asks_for_an_inert_text(call: &CallExpression<'_>) -> bool {
    let [argument] = call.arguments.as_slice() else {
        return false;
    };
    argument
        .as_expression()
        .and_then(literal_text)
        .is_some_and(|text| is_inert(&text))
}

impl Inert {
    fn call(&mut self, call: &CallExpression<'_>) -> bool {
        match call.callee.without_parentheses() {
            Expression::StaticMemberExpression(member) => {
                self.asked = Some(member.span);
                asks_for_an_inert_text(call)
            }
            Expression::CallExpression(_) | Expression::FunctionExpression(_) => {
                call.arguments.iter().all(Argument::is_expression)
            }
            _ => false,
        }
    }

    fn allows(&mut self, kind: AstKind<'_>) -> bool {
        match kind {
            AstKind::CallExpression(call) => self.call(call),
            AstKind::StaticMemberExpression(member) => {
                member.property.name == CONSTRUCTOR && self.asked == Some(member.span)
            }
            AstKind::IdentifierName(name) => name.name == CONSTRUCTOR,
            AstKind::Program(_)
            | AstKind::Function(_)
            | AstKind::FunctionBody(_)
            | AstKind::FormalParameters(_)
            | AstKind::BlockStatement(_)
            | AstKind::DebuggerStatement(_)
            | AstKind::EmptyStatement(_)
            | AstKind::ExpressionStatement(_)
            | AstKind::ReturnStatement(_)
            | AstKind::WhileStatement(_)
            | AstKind::BooleanLiteral(_)
            | AstKind::NumericLiteral(_)
            | AstKind::ObjectExpression(_)
            | AstKind::ParenthesizedExpression(_)
            | AstKind::StringLiteral(_)
            | AstKind::ThisExpression(_) => true,
            _ => false,
        }
    }
}

impl<'a> VisitJs<'a> for Inert {
    crate::hooks!(enter_node);

    fn enter_node(&mut self, kind: AstKind<'a>) {
        self.is_inert = self.is_inert && self.allows(kind);
    }
}

pub(super) fn is_inert(text: &str) -> bool {
    if text.len() > LONGEST_READ {
        return false;
    }
    let source = format!("(function () {{\n{text}\n}});");
    let alloc = Allocator::default();
    let parsed = parse_program(&alloc, &source);
    let mut inert = Inert {
        is_inert: !has_error(&parsed.diagnostics),
        asked: None,
    };
    inert.visit_program(&parsed.program);
    inert.is_inert
}

#[cfg(test)]
mod tests {
    use super::is_inert;

    #[test]
    fn a_text_that_names_nothing_is_inert() {
        for text in [
            "",
            "debugger",
            "debugger;",
            "while (true) {}",
            "return this",
            "return (function() {}.constructor(\"return this\")( ));",
        ] {
            assert!(is_inert(text), "{text}");
        }
    }

    #[test]
    fn a_text_that_may_reach_anything_is_not() {
        for text in [
            "L",
            "return typeof L",
            "return this.L",
            "return this['L']",
            "this[0] = 1",
            "for (const k in this) {}",
            "return eval",
            "return (function () {}).constructor",
            "return (function () {}).constructor(\"L\")()",
            "return (function () {}).constructor(\"re\" + this)()",
            "return (function () {}).constructor(\"a\", \"debugger\")",
            "return { L }",
            "return { ...this }",
            "return `${this}`",
            "return function L() {}",
            "return arguments",
            "import('L')",
            "}); L.c = {}; (function () {",
            "\\u004c()",
            "return (",
        ] {
            assert!(!is_inert(text), "{text}");
        }
        assert!(!is_inert(&";".repeat(257)));
    }
}
