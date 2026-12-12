use oxc_ast::ast::*;
use oxc_syntax::operator::{BinaryOperator, UnaryOperator};

use crate::bail::Bail;
use crate::builtins::args::{argument, charge_for_length, slot_capacity};
use crate::builtins::array::{array_ref, replace_items};
use crate::host::Host;
use crate::object::array_items;
use crate::ops::{to_js_string, to_number_value};
use crate::value::{Closure, Eval, FnCode, ObjKind, Value};

const MAX_SORTED: usize = 256;
const MAX_DEPTH: u32 = 32;
const LENGTH: &str = "length";
const UNMODELLED: &str =
    "a sort whose comparator or elements the evaluator cannot show pure and consistent";

fn refused<'a, T>() -> Eval<'a, T> {
    Err(Bail::Unsupported(&UNMODELLED).into())
}

struct Reads {
    members: bool,
    bare: bool,
    max_index: Option<usize>,
}

fn param_names<'p>(params: &'p FormalParameters<'_>) -> Option<Vec<&'p str>> {
    if params.rest.is_some() {
        return None;
    }
    params
        .items
        .iter()
        .map(|item| match &item.pattern {
            BindingPattern::BindingIdentifier(id) if item.initializer.is_none() => {
                Some(id.name.as_str())
            }
            _ => None,
        })
        .collect()
}

fn literal_test(test: &Expression<'_>) -> Option<bool> {
    match test.without_parentheses() {
        Expression::BooleanLiteral(literal) => Some(literal.value),
        Expression::NumericLiteral(literal) => {
            Some(literal.value != 0.0 && !literal.value.is_nan())
        }
        _ => None,
    }
}

fn picked<'k, 'a>(expr: &'k Expression<'a>, depth: u32) -> &'k Expression<'a> {
    let inner = expr.without_parentheses();
    let Expression::ConditionalExpression(conditional) = inner else {
        return inner;
    };
    match literal_test(&conditional.test) {
        Some(_) if depth >= MAX_DEPTH => inner,
        Some(true) => picked(&conditional.consequent, depth + 1),
        Some(false) => picked(&conditional.alternate, depth + 1),
        None => inner,
    }
}

fn index_key(expr: &Expression<'_>) -> Option<usize> {
    let Expression::NumericLiteral(number) = picked(expr, 0) else {
        return None;
    };
    let value = number.value;
    (value >= 0.0 && value.fract() == 0.0 && value < MAX_SORTED as f64).then_some(value as usize)
}

fn pure_unary(operator: UnaryOperator) -> bool {
    !matches!(operator, UnaryOperator::Delete)
}

fn pure_binary(operator: BinaryOperator) -> bool {
    !matches!(operator, BinaryOperator::In | BinaryOperator::Instanceof)
}

fn param_object(expr: &Expression<'_>, params: &[&str]) -> bool {
    matches!(picked(expr, 0), Expression::Identifier(id) if params.contains(&id.name.as_str()))
}

fn pure(expr: &Expression<'_>, params: &[&str], reads: &mut Reads, depth: u32) -> bool {
    if depth > MAX_DEPTH {
        return false;
    }
    let next = depth + 1;
    match expr {
        Expression::NumericLiteral(_)
        | Expression::StringLiteral(_)
        | Expression::BooleanLiteral(_)
        | Expression::NullLiteral(_) => true,
        Expression::Identifier(id) => {
            reads.bare = true;
            params.contains(&id.name.as_str())
        }
        Expression::ParenthesizedExpression(inner) => pure(&inner.expression, params, reads, next),
        Expression::ComputedMemberExpression(member) => {
            let Some(index) = index_key(&member.expression) else {
                return false;
            };
            reads.members = true;
            reads.max_index = reads.max_index.max(Some(index));
            param_object(&member.object, params)
        }
        Expression::StaticMemberExpression(member) => {
            reads.members = true;
            member.property.name == LENGTH && param_object(&member.object, params)
        }
        Expression::UnaryExpression(unary) => {
            pure_unary(unary.operator) && pure(&unary.argument, params, reads, next)
        }
        Expression::BinaryExpression(binary) => {
            pure_binary(binary.operator)
                && pure(&binary.left, params, reads, next)
                && pure(&binary.right, params, reads, next)
        }
        Expression::LogicalExpression(logical) => {
            pure(&logical.left, params, reads, next) && pure(&logical.right, params, reads, next)
        }
        Expression::ConditionalExpression(conditional) => {
            pure(&conditional.test, params, reads, next)
                && pure(&conditional.consequent, params, reads, next)
                && pure(&conditional.alternate, params, reads, next)
        }
        _ => false,
    }
}

fn returned<'k, 'a>(body: &'k FunctionBody<'a>) -> Option<&'k Expression<'a>> {
    if !body.directives.is_empty() {
        return None;
    }
    match body.statements.as_slice() {
        [Statement::ReturnStatement(ret)] => ret.argument.as_ref(),
        _ => None,
    }
}

fn comparator_reads(closure: &Closure<'_>) -> Option<Reads> {
    let (params, body) = match closure.code {
        FnCode::Arrow(arrow) if !arrow.r#async => {
            let body = match &arrow.body {
                ArrowFunctionBody::FunctionBody(body) => returned(body)?,
                other => other.as_expression()?,
            };
            (param_names(&arrow.params)?, body)
        }
        FnCode::Function(function) if !function.r#async && !function.generator => (
            param_names(&function.params)?,
            returned(function.body.as_ref()?)?,
        ),
        _ => return None,
    };
    let mut reads = Reads {
        members: false,
        bare: false,
        max_index: None,
    };
    let pure = pure(body, &params, &mut reads, 0);
    (pure && !(reads.members && reads.bare)).then_some(reads)
}

fn closure_of(value: &Value<'_>) -> Option<Reads> {
    let obj = value.as_object()?;
    let borrowed = obj.borrow();
    match &borrowed.kind {
        ObjKind::Function(closure) => comparator_reads(closure),
        _ => None,
    }
}

fn primitive(value: &Value<'_>) -> bool {
    !matches!(value, Value::Object(_) | Value::Undefined)
}

fn element_fits(value: &Value<'_>, reads: &Reads) -> bool {
    if !reads.members {
        return primitive(value);
    }
    let Some(obj) = value.as_object() else {
        return false;
    };
    let Some(items) = array_items(obj) else {
        return false;
    };
    matches!(obj.borrow().kind, ObjKind::Array(_))
        && reads.max_index.is_none_or(|index| index < items.len())
        && items.iter().all(|item| !matches!(item, Value::Object(_)))
}

fn compare<'a>(
    host: &mut dyn Host<'a>,
    comparator: &Value<'a>,
    a: &Value<'a>,
    b: &Value<'a>,
) -> Eval<'a, f64> {
    let Ok(result) = host.call_value(comparator, Value::Undefined, &[a.clone(), b.clone()]) else {
        return refused();
    };
    if matches!(result, Value::Object(_)) {
        return refused();
    }
    let Ok(number) = to_number_value(&result, host) else {
        return refused();
    };
    Ok(if number.is_nan() { 0.0 } else { number })
}

fn merge_sorted<'a>(
    host: &mut dyn Host<'a>,
    comparator: &Value<'a>,
    items: Vec<(usize, Value<'a>)>,
) -> Eval<'a, Vec<(usize, Value<'a>)>> {
    if items.len() < 2 {
        return Ok(items);
    }
    let mut left = items;
    let right = left.split_off(left.len() / 2);
    let left = merge_sorted(host, comparator, left)?;
    let right = merge_sorted(host, comparator, right)?;
    let mut out = Vec::with_capacity(left.len() + right.len());
    let (mut l, mut r) = (left.into_iter().peekable(), right.into_iter().peekable());
    while let (Some(a), Some(b)) = (l.peek(), r.peek()) {
        if compare(host, comparator, &b.1, &a.1)? < 0.0 {
            out.extend(r.next());
        } else {
            out.extend(l.next());
        }
    }
    out.extend(l);
    out.extend(r);
    Ok(out)
}

fn consistent<'a>(
    host: &mut dyn Host<'a>,
    comparator: &Value<'a>,
    sorted: &[(usize, Value<'a>)],
) -> Eval<'a, bool> {
    for (i, (first, a)) in sorted.iter().enumerate() {
        for (second, b) in &sorted[i + 1..] {
            let forward = compare(host, comparator, a, b)?;
            let backward = compare(host, comparator, b, a)?;
            let tied = forward == 0.0 && backward == 0.0;
            let ordered = forward < 0.0 && backward > 0.0;
            if !(ordered || (tied && first < second)) {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

fn compared<'a>(
    host: &mut dyn Host<'a>,
    comparator: &Value<'a>,
    items: Vec<Value<'a>>,
) -> Eval<'a, Vec<Value<'a>>> {
    let Some(reads) = closure_of(comparator) else {
        return refused();
    };
    if !items.iter().all(|item| element_fits(item, &reads)) {
        return refused();
    }
    let sorted = merge_sorted(host, comparator, items.into_iter().enumerate().collect())?;
    if !consistent(host, comparator, &sorted)? {
        return refused();
    }
    Ok(sorted.into_iter().map(|(_, value)| value).collect())
}

fn by_text<'a>(host: &mut dyn Host<'a>, items: Vec<Value<'a>>) -> Eval<'a, Vec<Value<'a>>> {
    if !items.iter().all(primitive) {
        return refused();
    }
    let mut keyed = Vec::with_capacity(items.len());
    for item in items {
        keyed.push((to_js_string(&item, host)?, item));
    }
    keyed.sort_by(|(a, _), (b, _)| a.units().cmp(b.units()));
    Ok(keyed.into_iter().map(|(_, value)| value).collect())
}

pub(super) fn native_sort<'a>(
    host: &mut dyn Host<'a>,
    this: Value<'a>,
    args: &[Value<'a>],
) -> Eval<'a, Value<'a>> {
    let obj = array_ref(host, &this)?;
    let items = array_items(&obj).unwrap_or_default();
    if items.len() > MAX_SORTED || items.iter().any(|item| matches!(item, Value::Undefined)) {
        return refused();
    }
    charge_for_length(host, items.len())?;
    let comparator = argument(args, 0);
    let sorted = match comparator {
        Value::Undefined => by_text(host, items)?,
        ref callable if callable.is_callable() => compared(host, callable, items)?,
        _ => return refused(),
    };
    let charged = slot_capacity(&obj);
    replace_items(host, &obj, sorted, charged)?;
    Ok(this)
}
