use std::rc::Rc;

use oxc_ast::ast::{ComputedMemberExpression, Expression};
use oxc_syntax::operator::BinaryOperator;

use crate::bail::Bail;
use crate::compile::expr::{compile_expression, node};
use crate::compile::scope::ScopeChain;
use crate::compile::{Code, Compiler};
use crate::host::Host;
use crate::interp::Interp;
use crate::ops::{binary_fast, to_js_string};
use crate::stack;
use crate::value::{Eval, JsString, PropKey, Value};

const FIXED: [(usize, &str); 10] = [
    (3, " "),
    (7, " "),
    (10, " "),
    (15, " "),
    (18, ":"),
    (21, ":"),
    (24, " "),
    (25, "G"),
    (26, "M"),
    (27, "T"),
];

const CLOCK_CHARACTER: &str = "a character of Date() that depends on the clock or the time zone";

struct Parts<'a> {
    left: &'a Expression<'a>,
    callee: &'a Expression<'a>,
}

fn parts<'a>(node: &'a ComputedMemberExpression<'a>) -> Option<Parts<'a>> {
    let Expression::BinaryExpression(sum) = node.object.without_parentheses() else {
        return None;
    };
    let Expression::CallExpression(call) = sum.right.without_parentheses() else {
        return None;
    };
    let callee = call.callee.without_parentheses();
    let plain_callee = callee.as_member_expression().is_none()
        && !matches!(callee, Expression::Identifier(id) if id.name.as_str() == "eval");
    let fits = !node.optional
        && sum.operator == BinaryOperator::Addition
        && !call.optional
        && call.arguments.is_empty()
        && plain_callee;
    fits.then_some(Parts {
        left: &sum.left,
        callee: &call.callee,
    })
}

pub(super) fn character<'a>(
    interp: &mut Interp<'a>,
    left: &Value<'a>,
    key: &PropKey,
) -> Eval<'a, Value<'a>> {
    let prefix = to_js_string(left, interp)?;
    let PropKey::Index(index) = key else {
        return Err(Bail::Unsupported(&CLOCK_CHARACTER).into());
    };
    let index = *index as usize;
    if let Some(unit) = prefix.code_unit_at(index) {
        return Ok(Value::Str(JsString::from_units(vec![unit])));
    }
    let at = index - prefix.len();
    FIXED
        .iter()
        .find(|(fixed, _)| *fixed == at)
        .map(|(_, text)| Value::Str(JsString::from_str(text)))
        .ok_or_else(|| Bail::Unsupported(&CLOCK_CHARACTER).into())
}

pub(super) fn compile_clock_read<'a>(
    member: &'a ComputedMemberExpression<'a>,
    scope: &Rc<ScopeChain>,
    cx: &mut Compiler<'_, 'a>,
) -> Option<Code<'a>> {
    let parts = parts(member)?;
    let left = compile_expression(parts.left, scope, cx);
    let callee = compile_expression(parts.callee, scope, cx);
    let key = compile_expression(&member.expression, scope, cx);
    Some(node(move |interp, frame, reach| {
        interp.budget.spend(1)?;
        let left = stack::maybe_grow(|| left.run(interp, frame, reach))?;
        let function = callee.run(interp, frame, reach)?;
        if interp.sink_date(&function) && left.as_object().is_none() {
            let held = key.run(interp, frame, reach)?;
            let key = interp.operator_key(&held)?;
            return character(interp, &left, &key);
        }
        let right = interp.call(&function, Value::Undefined, &[])?;
        let target = binary_fast(BinaryOperator::Addition, &left, &right, interp)?;
        let held = key.run(interp, frame, reach)?;
        if let Some(value) = interp.element(&target, &held)? {
            return Ok(value);
        }
        let key = interp.operator_key(&held)?;
        interp.get_property(&target, &key)
    }))
}
