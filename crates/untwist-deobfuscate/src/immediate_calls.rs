use oxc_allocator::TakeIn;
use oxc_ast::ast::*;
use oxc_span::SPAN;
use oxc_syntax::operator::UnaryOperator;
use untwist_core::ast_util::inline::returned_expression;
use untwist_core::ast_util::literal::is_safe_literal;
use untwist_core::pass::{Cx, ExpressionKind, ExpressionVariants, Interest, Locality, Pass};

pub const PASS: &str = "inline-immediate-calls";

const ACTED_ON_EXPRESSIONS: ExpressionVariants =
    ExpressionVariants::of(&[ExpressionKind::CallExpression]);

#[derive(Default)]
pub struct InlineImmediateCalls;

pub fn boxed<'a>() -> Box<dyn Pass<'a> + 'a> {
    Box::new(InlineImmediateCalls)
}

fn bare_function<'k, 'a>(call: &'k CallExpression<'a>) -> Option<&'k Function<'a>> {
    if call.optional || call.type_arguments.is_some() {
        return None;
    }
    let Expression::FunctionExpression(function) = call.callee.without_parentheses() else {
        return None;
    };
    let plain = function.id.is_none()
        && !function.r#async
        && !function.generator
        && function.params.rest.is_none()
        && function
            .body
            .as_ref()
            .is_some_and(|body| body.directives.is_empty());
    plain.then_some(&**function)
}

pub(crate) fn is_literal_tree(expr: &Expression<'_>) -> bool {
    match expr.without_parentheses() {
        Expression::UnaryExpression(unary) => {
            unary.operator != UnaryOperator::Delete && is_literal_tree(&unary.argument)
        }
        Expression::BinaryExpression(binary) => {
            is_literal_tree(&binary.left) && is_literal_tree(&binary.right)
        }
        Expression::LogicalExpression(logical) => {
            is_literal_tree(&logical.left) && is_literal_tree(&logical.right)
        }
        Expression::ConditionalExpression(conditional) => {
            is_literal_tree(&conditional.test)
                && is_literal_tree(&conditional.consequent)
                && is_literal_tree(&conditional.alternate)
        }
        other => is_safe_literal(other),
    }
}

fn returns_a_literal(call: &CallExpression<'_>) -> bool {
    let Some(function) = bare_function(call) else {
        return false;
    };
    call.arguments.is_empty()
        && function.params.items.is_empty()
        && returned_expression(function).is_some_and(is_literal_tree)
}

fn param_name<'k>(param: &'k FormalParameter<'_>) -> Option<&'k str> {
    if param.initializer.is_some() {
        return None;
    }
    match &param.pattern {
        BindingPattern::BindingIdentifier(id) => Some(id.name.as_str()),
        _ => None,
    }
}

fn names(expr: &Expression<'_>, name: &str) -> bool {
    matches!(expr.without_parentheses(), Expression::Identifier(id) if id.name == name)
}

fn binary_wrapper(call: &CallExpression<'_>) -> Option<BinaryOperator> {
    let function = bare_function(call)?;
    let [first, second] = function.params.items.as_slice() else {
        return None;
    };
    let (first, second) = (param_name(first)?, param_name(second)?);
    let spread = call
        .arguments
        .iter()
        .any(|argument| matches!(argument, Argument::SpreadElement(_)));
    if first == second || call.arguments.len() != 2 || spread {
        return None;
    }
    let Expression::BinaryExpression(binary) = returned_expression(function)?.without_parentheses()
    else {
        return None;
    };
    (names(&binary.left, first) && names(&binary.right, second)).then_some(binary.operator)
}

fn returned_literal<'a>(call: &mut CallExpression<'a>, cx: &Cx<'a, '_>) -> Option<Expression<'a>> {
    let Expression::FunctionExpression(function) = call.callee.without_parentheses_mut() else {
        return None;
    };
    let body = function.body.as_mut()?;
    let mut statement = body.statements.first_mut()?;
    while let Statement::BlockStatement(block) = statement {
        statement = block.body.first_mut()?;
    }
    let Statement::ReturnStatement(ret) = statement else {
        return None;
    };
    Some(ret.argument.as_mut()?.take_in(cx))
}

fn inlined_operation<'a>(
    call: &mut CallExpression<'a>,
    operator: BinaryOperator,
    cx: &Cx<'a, '_>,
) -> Option<Expression<'a>> {
    let mut arguments = call.arguments.iter_mut();
    let left = arguments.next()?.as_expression_mut()?.take_in(cx);
    let right = arguments.next()?.as_expression_mut()?.take_in(cx);
    Some(Expression::new_binary_expression(
        SPAN, left, operator, right, cx,
    ))
}

fn replacement<'a>(call: &mut CallExpression<'a>, cx: &Cx<'a, '_>) -> Option<Expression<'a>> {
    if returns_a_literal(call) {
        return returned_literal(call, cx);
    }
    let operator = binary_wrapper(call)?;
    inlined_operation(call, operator, cx)
}

impl<'a> Pass<'a> for InlineImmediateCalls {
    fn name(&self) -> &'static str {
        PASS
    }

    fn locality(&self) -> Locality {
        Locality::Local
    }

    fn interest(&self) -> Interest {
        Interest::EXIT_EXPRESSION.on_expressions(ACTED_ON_EXPRESSIONS)
    }

    fn requires_extended(&self) -> bool {
        true
    }

    fn exit_expression(&mut self, expr: &mut Expression<'a>, cx: &mut Cx<'a, '_>) {
        let Expression::CallExpression(call) = expr else {
            return;
        };
        let Some(inlined) = replacement(call, cx) else {
            return;
        };
        *expr = inlined;
        cx.changed();
    }
}
