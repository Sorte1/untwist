use oxc_ast::ast::*;
use oxc_ast_visit::{walk_js, VisitJs};
use oxc_span::Span;
use rustc_hash::FxHashMap;
use untwist_eval::value::JsString;

const SPLIT: &str = "split";
const REVERSE: &str = "reverse";
const JOIN: &str = "join";

struct Chains<'m> {
    known: &'m FxHashMap<Span, JsString>,
    found: Vec<(Span, JsString)>,
}

impl Chains<'_> {
    fn text(&self, expr: &Expression<'_>) -> Option<JsString> {
        match expr.without_parentheses() {
            Expression::StringLiteral(literal) => Some(JsString::from_str(literal.value.as_str()?)),
            Expression::ComputedMemberExpression(member) => self.known.get(&member.span).cloned(),
            _ => None,
        }
    }

    fn method<'k, 'a>(
        &self,
        call: &'k CallExpression<'a>,
        name: &str,
        empty_argument: bool,
    ) -> Option<&'k Expression<'a>> {
        let member = call.callee.without_parentheses().as_member_expression()?;
        if call.optional || member.optional() {
            return None;
        }
        let named = match member {
            MemberExpression::StaticMemberExpression(member) => member.property.name == name,
            MemberExpression::ComputedMemberExpression(member) => {
                self.text(&member.expression)?.eq_str(name)
            }
            MemberExpression::PrivateFieldExpression(_) => false,
        };
        let arguments = match call.arguments.as_slice() {
            [] => !empty_argument,
            [only] => {
                empty_argument
                    && only
                        .as_expression()
                        .and_then(|argument| self.text(argument))
                        .is_some_and(|text| text.is_empty())
            }
            _ => false,
        };
        (named && arguments).then(|| member.object())
    }

    fn inner_call<'k, 'a>(
        &self,
        call: &'k CallExpression<'a>,
        name: &str,
        empty_argument: bool,
    ) -> Option<&'k CallExpression<'a>> {
        match self
            .method(call, name, empty_argument)?
            .without_parentheses()
        {
            Expression::CallExpression(inner) => Some(inner),
            _ => None,
        }
    }

    fn reversed(&self, join: &CallExpression<'_>) -> Option<JsString> {
        let reverse = self.inner_call(join, JOIN, true)?;
        let split = self.inner_call(reverse, REVERSE, false)?;
        let base = self.text(self.method(split, SPLIT, true)?)?;
        let units: Vec<u16> = base.units().iter().rev().copied().collect();
        Some(JsString::from_units(units))
    }
}

impl<'a> VisitJs<'a> for Chains<'_> {
    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        if let Some(text) = self.reversed(it) {
            self.found.push((it.span, text));
        }
        walk_js::walk_call_expression(self, it);
    }
}

pub(super) fn reversed_texts(
    program: &Program<'_>,
    known: &FxHashMap<Span, JsString>,
) -> Vec<(Span, JsString)> {
    let mut chains = Chains {
        known,
        found: Vec::new(),
    };
    chains.visit_program(program);
    chains.found
}
