use oxc_ast::ast::*;
use oxc_syntax::operator::{BinaryOperator, UnaryOperator};
use untwist_eval::fold::{fold_literal_chain, Const};
use untwist_eval::stack;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Number,
    Text,
}

#[derive(Debug, PartialEq)]
pub(crate) enum Exact {
    Number(f64),
    Text(String),
}

fn kind_of(expr: &Expression<'_>) -> Option<Kind> {
    match expr.without_parentheses() {
        Expression::NumericLiteral(_) => Some(Kind::Number),
        Expression::StringLiteral(text) => text.value.as_str().map(|_| Kind::Text),
        Expression::UnaryExpression(unary) => match unary.operator {
            UnaryOperator::UnaryNegation | UnaryOperator::UnaryPlus => {
                stack::maybe_grow(|| kind_of(&unary.argument)).filter(|kind| *kind == Kind::Number)
            }
            _ => None,
        },
        Expression::BinaryExpression(binary) => stack::maybe_grow(|| kind_of_binary(binary)),
        _ => None,
    }
}

fn kind_of_binary(binary: &BinaryExpression<'_>) -> Option<Kind> {
    let kind = kind_of(&binary.left)?;
    if kind_of(&binary.right)? != kind {
        return None;
    }
    let exact = match kind {
        Kind::Text => binary.operator == BinaryOperator::Addition,
        Kind::Number => {
            matches!(
                binary.operator,
                BinaryOperator::Addition
                    | BinaryOperator::Subtraction
                    | BinaryOperator::Multiplication
            )
        }
    };
    exact.then_some(kind)
}

pub(crate) fn exact_constant(expr: &Expression<'_>) -> Option<Exact> {
    let inner = expr.without_parentheses();
    if !matches!(inner, Expression::BinaryExpression(_)) {
        return None;
    }
    kind_of(inner)?;
    match fold_literal_chain(inner)? {
        Const::Num(value) if value.is_finite() && value.is_sign_positive() => {
            Some(Exact::Number(value))
        }
        Const::Str(text) => Some(Exact::Text(text)),
        _ => None,
    }
}

pub(crate) fn is_exact_number(expr: &Expression<'_>) -> bool {
    kind_of(expr) == Some(Kind::Number)
}

#[cfg(test)]
mod tests {
    use oxc_allocator::Allocator;
    use untwist_core::parse::{parse_with, SourceType};

    use super::*;

    fn read(text: &str) -> Option<Exact> {
        let alloc = Allocator::default();
        let source = format!("({text});");
        let parsed = parse_with(&alloc, &source, SourceType::cjs());
        let [Statement::ExpressionStatement(statement)] = parsed.program.body.as_slice() else {
            panic!("one expression: {text}");
        };
        exact_constant(&statement.expression)
    }

    #[test]
    fn sums_differences_and_products_of_number_literals_are_read() {
        for (text, value) in [
            ("1-1", 0.0),
            ("-5+5", 0.0),
            ("+4-4", 0.0),
            ("0x3*0x2-0x5", 1.0),
            ("-0x24b3+-0x1668+-0x1*-0x3b1b", 0.0),
            ("(2-1)*(3+4)", 7.0),
            ("0.1+0.2", 0.1 + 0.2),
        ] {
            assert_eq!(read(text), Some(Exact::Number(value)), "{text}");
        }
    }

    #[test]
    fn joined_string_literals_are_read() {
        for (text, value) in [("'lo'+'g'", "log"), ("'c'+('on'+'sole')", "console")] {
            assert_eq!(read(text), Some(Exact::Text(value.to_string())), "{text}");
        }
    }

    #[test]
    fn a_value_that_is_not_a_plain_positive_number_is_not_read() {
        for text in ["0*-1", "-0-0", "2-3", "1e308*10", "1e308*10-1e308*10"] {
            assert_eq!(read(text), None, "{text}");
        }
    }

    #[test]
    fn anything_but_literals_and_those_operators_is_not_read() {
        for text in [
            "0",
            "'log'",
            "-0",
            "(0,0)",
            "(0,0)+0",
            "0+(0,1)",
            "0/1",
            "4%2",
            "2**0-1",
            "1>>1",
            "-1>>>31",
            "~-1+0",
            "'5'-5",
            "'lo'+9",
            "''+0",
            "0+''",
            "true-1",
            "0n*1n",
            "x-x",
            "0*f()",
            "0*{valueOf(){return 1}}",
            "[]*1",
            "`a`+'b'",
            "'a'+`b`",
            "0*(x=1)",
            "undefined-0",
            "NaN-NaN",
            "+'0'+0",
            "!0+0",
        ] {
            assert_eq!(read(text), None, "{text}");
        }
    }
}
