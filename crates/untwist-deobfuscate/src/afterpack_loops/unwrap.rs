use oxc_allocator::{TakeIn, Vec as AVec};
use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, VisitMut};
use oxc_span::{GetSpan, Span, SPAN};
use rustc_hash::FxHashMap;
use untwist_core::pass::Cx;

use crate::callable::Callee;
use crate::error_text::ErrorText;
use crate::hooked::{Hooks, HooksMut};

const CONTEXT_NAMES: [&str; 2] = ["yield", "await"];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Position {
    Callee,
    Operand,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Shape {
    Boxed,
    Chosen,
    Applied,
}

fn below<'k, 'a>(parent: &'k Expression<'a>) -> Option<(&'k Expression<'a>, Position)> {
    match parent {
        Expression::CallExpression(call) => Some((&call.callee, Position::Callee)),
        Expression::TaggedTemplateExpression(tagged) => Some((&tagged.tag, Position::Callee)),
        Expression::ChainExpression(chain) => match &chain.expression {
            ChainElement::CallExpression(call) => Some((&call.callee, Position::Callee)),
            _ => None,
        },
        Expression::UnaryExpression(unary)
            if matches!(
                unary.operator,
                UnaryOperator::Delete | UnaryOperator::Typeof
            ) =>
        {
            Some((&unary.argument, Position::Operand))
        }
        _ => None,
    }
}

fn positions(program: &Program<'_>) -> FxHashMap<Span, Position> {
    let mut found = FxHashMap::default();
    let mut expression = |it: &Expression<'_>| {
        if let Some((child, position)) = below(it) {
            found.insert(child.without_parentheses().span(), position);
        }
    };
    Hooks {
        expression: Some(&mut expression),
        ..Hooks::default()
    }
    .visit_program(program);
    found
}

fn is_reference(expr: &Expression<'_>) -> bool {
    matches!(
        expr.without_parentheses(),
        Expression::StaticMemberExpression(_)
            | Expression::ComputedMemberExpression(_)
            | Expression::PrivateFieldExpression(_)
            | Expression::ChainExpression(_)
            | Expression::Identifier(_)
    )
}

fn always_truthy(expr: &Expression<'_>) -> bool {
    matches!(
        expr.without_parentheses(),
        Expression::ArrayExpression(_) | Expression::ObjectExpression(_)
    )
}

fn single_element<'k, 'a>(expr: &'k Expression<'a>) -> Option<&'k Expression<'a>> {
    let Expression::ArrayExpression(array) = expr.without_parentheses() else {
        return None;
    };
    match array.elements.as_slice() {
        [only] => only.as_expression(),
        _ => None,
    }
}

fn boxed_source<'k, 'a>(object: &'k Expression<'a>) -> Option<&'k Expression<'a>> {
    match object.without_parentheses() {
        Expression::LogicalExpression(logical)
            if logical.operator == LogicalOperator::Or && always_truthy(&logical.left) =>
        {
            single_element(&logical.left)
        }
        other => single_element(other),
    }
}

fn is_boxed(expr: &Expression<'_>) -> bool {
    let Expression::ComputedMemberExpression(member) = expr else {
        return false;
    };
    let zero = matches!(&member.expression, Expression::NumericLiteral(n) if n.value == 0.0);
    zero && !member.optional && boxed_source(&member.object).is_some()
}

fn literal_truth(expr: &Expression<'_>) -> Option<bool> {
    match expr.without_parentheses() {
        Expression::BooleanLiteral(literal) => Some(literal.value),
        Expression::NumericLiteral(literal) => {
            Some(literal.value != 0.0 && !literal.value.is_nan())
        }
        _ => None,
    }
}

fn is_chosen(expr: &Expression<'_>) -> bool {
    matches!(expr, Expression::ConditionalExpression(conditional) if literal_truth(&conditional.test).is_some())
}

fn inert_argument(argument: &Argument<'_>) -> bool {
    matches!(
        argument
            .as_expression()
            .map(Expression::without_parentheses),
        Some(
            Expression::NumericLiteral(_)
                | Expression::StringLiteral(_)
                | Expression::BooleanLiteral(_)
                | Expression::NullLiteral(_)
        )
    )
}

fn parameter_names<'k>(arrow: &'k ArrowFunctionExpression<'_>) -> Option<Vec<&'k str>> {
    if arrow.params.rest.is_some() {
        return None;
    }
    arrow
        .params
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

fn returned<'k, 'a>(arrow: &'k ArrowFunctionExpression<'a>) -> Option<&'k Expression<'a>> {
    if let Some(expression) = arrow.get_expression() {
        return Some(expression);
    }
    let body = arrow.get_function_body()?;
    match (body.directives.is_empty(), body.statements.as_slice()) {
        (true, [Statement::ReturnStatement(ret)]) => ret.argument.as_ref(),
        _ => None,
    }
}

fn names_none(expr: &Expression<'_>, avoided: &[&str]) -> bool {
    let mut hit = false;
    let mut reference = |it: &IdentifierReference<'_>| {
        let name = it.name.as_str();
        hit |= avoided.contains(&name) || CONTEXT_NAMES.contains(&name);
    };
    Hooks {
        reference: Some(&mut reference),
        ..Hooks::default()
    }
    .visit_expression(expr);
    !hit
}

fn applied_arrow<'k, 'a>(expr: &'k Expression<'a>) -> Option<&'k ArrowFunctionExpression<'a>> {
    let Expression::CallExpression(call) = expr else {
        return None;
    };
    let Expression::ArrowFunctionExpression(arrow) = call.callee.without_parentheses() else {
        return None;
    };
    let plain = !call.optional && !arrow.r#async && call.arguments.iter().all(inert_argument);
    let names = parameter_names(arrow)?;
    let value = returned(arrow)?;
    (plain && names_none(value, &names)).then_some(arrow)
}

fn shape(expr: &Expression<'_>) -> Option<Shape> {
    if is_boxed(expr) {
        return Some(Shape::Boxed);
    }
    if is_chosen(expr) {
        return Some(Shape::Chosen);
    }
    applied_arrow(expr).map(|_| Shape::Applied)
}

fn take_boxed<'a>(expr: &mut Expression<'a>, cx: &Cx<'a, '_>) -> Option<Expression<'a>> {
    let Expression::ComputedMemberExpression(member) = expr else {
        return None;
    };
    let object = match member.object.without_parentheses_mut() {
        Expression::LogicalExpression(logical) => &mut logical.left,
        other => other,
    };
    let Expression::ArrayExpression(array) = object.without_parentheses_mut() else {
        return None;
    };
    Some(array.elements.first_mut()?.as_expression_mut()?.take_in(cx))
}

fn take_chosen<'a>(expr: &mut Expression<'a>, cx: &Cx<'a, '_>) -> Option<Expression<'a>> {
    let Expression::ConditionalExpression(conditional) = expr else {
        return None;
    };
    let taken = match literal_truth(&conditional.test)? {
        true => &mut conditional.consequent,
        false => &mut conditional.alternate,
    };
    Some(taken.take_in(cx))
}

fn take_applied<'a>(expr: &mut Expression<'a>, cx: &Cx<'a, '_>) -> Option<Expression<'a>> {
    let Expression::CallExpression(call) = expr else {
        return None;
    };
    let Expression::ArrowFunctionExpression(arrow) = call.callee.without_parentheses_mut() else {
        return None;
    };
    if let Some(expression) = arrow.get_expression_mut() {
        return Some(expression.take_in(cx));
    }
    let body = arrow.get_function_body_mut()?;
    let Some(Statement::ReturnStatement(ret)) = body.statements.first_mut() else {
        return None;
    };
    Some(ret.argument.as_mut()?.take_in(cx))
}

struct Unwrap<'c, 'a, 'x> {
    cx: &'c Cx<'a, 'x>,
    printed: ErrorText,
    positions: FxHashMap<Span, Position>,
    changes: usize,
}

impl<'a> Unwrap<'_, 'a, '_> {
    fn pinned(&self, value: Expression<'a>) -> Expression<'a> {
        if !is_reference(&value) {
            return value;
        }
        let zero = Expression::new_numeric_literal(SPAN, 0.0, None, NumberBase::Decimal, self.cx);
        let parts = AVec::from_array_in([zero, value], self.cx);
        Expression::new_sequence_expression(SPAN, parts, self.cx)
    }

    fn allowed(&self, shape: Shape, position: Option<Position>) -> bool {
        match position {
            None => true,
            Some(Position::Operand) => false,
            Some(Position::Callee) => shape != Shape::Boxed,
        }
    }

    fn step(&mut self, it: &mut Expression<'a>, position: Option<Position>) -> bool {
        let Some(shape) = shape(it) else {
            return false;
        };
        if !self.allowed(shape, position) || self.printed.prints(it.span()) {
            return false;
        }
        let taken = match shape {
            Shape::Boxed => take_boxed(it, self.cx),
            Shape::Chosen => take_chosen(it, self.cx),
            Shape::Applied => take_applied(it, self.cx),
        };
        let Some(value) = taken else {
            return false;
        };
        *it = value;
        self.changes += 1;
        true
    }

    fn replace(&mut self, it: &mut Expression<'a>) {
        let position = self.positions.get(&it.span()).copied();
        let mut stepped = false;
        while self.step(it, position) {
            stepped = true;
        }
        if !stepped {
            return;
        }
        let value = self.cx.unnamed_value(it.take_in(self.cx));
        *it = match position {
            Some(Position::Callee) => self.pinned(value),
            _ => value,
        };
    }
}

pub(super) fn unwrap<'a>(program: &mut Program<'a>, cx: &Cx<'a, '_>) -> usize {
    let values = FxHashMap::default();
    let callee = Callee::new(program, cx.scoping(), &values, cx.opts.unsafe_transforms);
    let mut unwrap = Unwrap {
        cx,
        printed: ErrorText::of(program, &callee),
        positions: positions(program),
        changes: 0,
    };
    let mut expression = |it: &mut Expression<'a>| {
        unwrap.replace(it);
        true
    };
    HooksMut {
        expression: Some(&mut expression),
        ..HooksMut::default()
    }
    .visit_program(program);
    unwrap.changes
}
