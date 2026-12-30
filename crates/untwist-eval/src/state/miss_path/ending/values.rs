use oxc_ast::ast::{BinaryExpression, CallExpression, Expression, MemberExpression};
use oxc_span::Span;
use oxc_syntax::operator::{BinaryOperator, UnaryOperator};

use super::answers::DEEPEST;
use super::named;
use crate::stack;

const TEXT_FUNCTIONS: [&str; 6] = [
    "String",
    "decodeURIComponent",
    "encodeURIComponent",
    "decodeURI",
    "encodeURI",
    "unescape",
];
const TEXT_METHODS: [&str; 8] = [
    "replace",
    "slice",
    "substring",
    "substr",
    "charAt",
    "toString",
    "toLowerCase",
    "trim",
];
const FROM_CODES: [&str; 2] = ["fromCharCode", "fromCodePoint"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Callee<'a> {
    Name(&'a str),
    Key(&'a str),
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Read<'a> {
    pub(super) name: &'a str,
    pub(super) at: Span,
    pub(super) looped: bool,
}

#[derive(Debug)]
pub(super) enum Value<'a> {
    Text,
    Number,
    Undefined,
    Param(usize),
    Name(Read<'a>),
    Entry(&'a str, Box<Value<'a>>),
    Sum(Box<Value<'a>>, Box<Value<'a>>),
    Appended(Box<Value<'a>>),
    MadeFrom(Box<Value<'a>>),
    Returned(Callee<'a>),
    Other,
}

#[derive(Clone, Copy)]
pub(super) struct Reader<'s> {
    pub(super) decoder: &'s str,
    pub(super) looped: bool,
    is_key: bool,
    depth: usize,
}

fn is_arithmetic(operator: BinaryOperator) -> bool {
    matches!(
        operator,
        BinaryOperator::Subtraction
            | BinaryOperator::Multiplication
            | BinaryOperator::Division
            | BinaryOperator::Remainder
            | BinaryOperator::Exponential
            | BinaryOperator::BitwiseAnd
            | BinaryOperator::BitwiseOR
            | BinaryOperator::BitwiseXOR
            | BinaryOperator::ShiftLeft
            | BinaryOperator::ShiftRight
            | BinaryOperator::ShiftRightZeroFill
    )
}

pub(super) fn static_key<'a>(member: &MemberExpression<'a>) -> Option<&'a str> {
    match member {
        MemberExpression::StaticMemberExpression(it) => Some(it.property.name.as_str()),
        MemberExpression::ComputedMemberExpression(it) => {
            match it.expression.without_parentheses() {
                Expression::StringLiteral(key) => key.value.as_str(),
                _ => None,
            }
        }
        MemberExpression::PrivateFieldExpression(_) => None,
    }
}

impl<'s> Reader<'s> {
    pub(super) fn new(decoder: &'s str, looped: bool) -> Self {
        Self {
            decoder,
            looped,
            is_key: false,
            depth: 0,
        }
    }

    pub(super) fn key<'a>(self, expr: &Expression<'a>) -> Value<'a> {
        let reader = Self {
            is_key: true,
            ..self
        };
        reader.value(expr)
    }

    pub(super) fn callee<'a>(self, callee: &Expression<'a>) -> Option<Callee<'a>> {
        if let Some(id) = named(callee) {
            return Some(Callee::Name(id.name.as_str()));
        }
        let member = callee.without_parentheses().as_member_expression()?;
        named(member.object()).filter(|id| id.name == self.decoder)?;
        static_key(member).map(Callee::Key)
    }

    pub(super) fn value<'a>(self, expr: &Expression<'a>) -> Value<'a> {
        if self.depth >= DEEPEST {
            return Value::Other;
        }
        let deeper = Self {
            depth: self.depth + 1,
            ..self
        };
        stack::maybe_grow(|| deeper.value_here(expr))
    }

    fn value_here<'a>(self, expr: &Expression<'a>) -> Value<'a> {
        match expr.without_parentheses() {
            Expression::NumericLiteral(_) => Value::Number,
            Expression::StringLiteral(_) | Expression::TemplateLiteral(_) => Value::Text,
            Expression::UpdateExpression(_) => Value::Number,
            Expression::UnaryExpression(unary) => match unary.operator {
                UnaryOperator::Typeof => Value::Text,
                UnaryOperator::UnaryPlus
                | UnaryOperator::UnaryNegation
                | UnaryOperator::BitwiseNot => Value::Number,
                _ => Value::Other,
            },
            Expression::Identifier(id) => Value::Name(Read {
                name: id.name.as_str(),
                at: id.span,
                looped: self.looped,
            }),
            Expression::BinaryExpression(both) => self.combined(both),
            Expression::CallExpression(_) | Expression::ComputedMemberExpression(_)
                if self.is_key =>
            {
                Value::Other
            }
            Expression::CallExpression(call) => self.returned(call),
            Expression::ComputedMemberExpression(member) => match named(&member.object) {
                Some(id) => Value::Entry(id.name.as_str(), Box::new(self.key(&member.expression))),
                None => Value::Other,
            },
            _ => Value::Other,
        }
    }

    fn combined<'a>(self, both: &BinaryExpression<'a>) -> Value<'a> {
        match both.operator {
            BinaryOperator::Addition => Value::Sum(
                Box::new(self.value(&both.left)),
                Box::new(self.value(&both.right)),
            ),
            operator if is_arithmetic(operator) => Value::Number,
            _ => Value::Other,
        }
    }

    fn returned<'a>(self, call: &CallExpression<'a>) -> Value<'a> {
        if let Some(callee) = self.callee(&call.callee) {
            return match callee {
                Callee::Name(name) if TEXT_FUNCTIONS.contains(&name) => Value::Text,
                _ => Value::Returned(callee),
            };
        }
        let Some(member) = call.callee.without_parentheses().as_member_expression() else {
            return Value::Other;
        };
        let Some(key) = static_key(member) else {
            return Value::Other;
        };
        if FROM_CODES.contains(&key) && named(member.object()).is_some_and(|id| id.name == "String")
        {
            return Value::Text;
        }
        match TEXT_METHODS.contains(&key) {
            true => Value::MadeFrom(Box::new(self.value(member.object()))),
            false => Value::Other,
        }
    }
}
