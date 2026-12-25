use oxc_allocator::TakeIn;
use oxc_ast::ast::*;
use oxc_span::{GetSpan, Span, SPAN};
use oxc_syntax::operator::UnaryOperator;
use rustc_hash::FxHashSet;
use untwist_core::ast_util::inline::returned_expression;
use untwist_core::ast_util::literal::is_safe_literal;
use untwist_core::pass::{
    Cx, ExpressionKind, ExpressionVariants, Interest, Locality, Pass, StatementKind,
    StatementVariants,
};

use crate::printed_chain::links;
use untwist_core::printed_slot::quotes_constant;
use untwist_unminify::checked_text::{CheckedTexts, Matches};

pub const PASS: &str = "inline-immediate-calls";

const ACTED_ON_EXPRESSIONS: ExpressionVariants =
    ExpressionVariants::of(&[ExpressionKind::CallExpression]);

const PRINTING_EXPRESSIONS: ExpressionVariants = ExpressionVariants::of(&[
    ExpressionKind::CallExpression,
    ExpressionKind::ChainExpression,
    ExpressionKind::NewExpression,
    ExpressionKind::TaggedTemplateExpression,
    ExpressionKind::ArrayExpression,
    ExpressionKind::YieldExpression,
    ExpressionKind::AssignmentExpression,
    ExpressionKind::FunctionExpression,
]);

const ENTERED_STATEMENTS: StatementVariants = StatementVariants::of(&[
    StatementKind::ForOfStatement,
    StatementKind::ForStatement,
    StatementKind::VariableDeclaration,
    StatementKind::FunctionDeclaration,
]);

#[derive(Default)]
pub struct InlineImmediateCalls {
    printed: FxHashSet<Span>,
    armed: bool,
    active: bool,
    checked: CheckedTexts,
}

pub fn boxed<'a>() -> Box<dyn Pass<'a> + 'a> {
    Box::new(InlineImmediateCalls::default())
}

fn spread_arguments<'k, 'a>(
    arguments: &'k [Argument<'a>],
) -> impl Iterator<Item = &'k Expression<'a>> {
    arguments.iter().filter_map(|argument| match argument {
        Argument::SpreadElement(spread) => Some(&spread.argument),
        _ => None,
    })
}

fn spread_elements<'k, 'a>(
    elements: &'k [ArrayExpressionElement<'a>],
) -> impl Iterator<Item = &'k Expression<'a>> {
    elements.iter().filter_map(|element| match element {
        ArrayExpressionElement::SpreadElement(spread) => Some(&spread.argument),
        _ => None,
    })
}

fn destructured_inits<'k, 'a>(
    declaration: &'k VariableDeclaration<'a>,
) -> impl Iterator<Item = &'k Expression<'a>> {
    declaration
        .declarations
        .iter()
        .filter(|declarator| !matches!(declarator.id, BindingPattern::BindingIdentifier(_)))
        .filter_map(|declarator| declarator.init.as_ref())
}

fn printed_positions<'k, 'a>(expr: &'k Expression<'a>, mut each: impl FnMut(&'k Expression<'a>)) {
    match expr {
        Expression::CallExpression(call) => {
            each(&call.callee);
            spread_arguments(&call.arguments).for_each(each);
        }
        Expression::ChainExpression(chain) => {
            if let ChainElement::CallExpression(call) = &chain.expression {
                each(&call.callee);
                spread_arguments(&call.arguments).for_each(each);
            }
        }
        Expression::NewExpression(new) => {
            each(&new.callee);
            spread_arguments(&new.arguments).for_each(each);
        }
        Expression::TaggedTemplateExpression(tagged) => each(&tagged.tag),
        Expression::ArrayExpression(array) => spread_elements(&array.elements).for_each(each),
        Expression::YieldExpression(yielded) if yielded.delegate => {
            yielded.argument.iter().for_each(each);
        }
        Expression::AssignmentExpression(assignment) => {
            if matches!(
                assignment.left,
                AssignmentTarget::ArrayAssignmentTarget(_)
                    | AssignmentTarget::ObjectAssignmentTarget(_)
            ) {
                each(&assignment.right);
            }
        }
        _ => {}
    }
}

fn printed_statement_positions<'k, 'a>(
    statement: &'k Statement<'a>,
    each: impl FnMut(&'k Expression<'a>),
) {
    match statement {
        Statement::ForOfStatement(for_of) => std::iter::once(&for_of.right).for_each(each),
        Statement::ForStatement(for_statement) => {
            if let Some(ForStatementInit::VariableDeclaration(declaration)) = &for_statement.init {
                destructured_inits(declaration).for_each(each);
            }
        }
        Statement::VariableDeclaration(declaration) => {
            destructured_inits(declaration).for_each(each);
        }
        _ => {}
    }
}

fn immediate_call_spans(position: &Expression<'_>, printed: &mut FxHashSet<Span>) {
    let call = links(position).find_map(|link| match link.without_parentheses() {
        Expression::CallExpression(call) => Some(call),
        _ => None,
    });
    if let Some(call) = call {
        if matches!(
            call.callee.without_parentheses(),
            Expression::FunctionExpression(_)
        ) {
            printed.insert(call.span());
        }
    }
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

fn is_literal_tree(expr: &Expression<'_>) -> bool {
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

fn foldable(call: &CallExpression<'_>) -> bool {
    returns_a_literal(call) || binary_wrapper(call).is_some()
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
        let exit = Interest::EXIT_EXPRESSION;
        if !self.armed {
            return exit.on_expressions(ACTED_ON_EXPRESSIONS);
        }
        (Interest::ENTER_PROGRAM
            | Interest::ENTER_STATEMENT
            | Interest::ENTER_EXPRESSION
            | Interest::EXIT_FUNCTION
            | exit)
            .on_expressions(PRINTING_EXPRESSIONS)
            .on_statements(ENTERED_STATEMENTS)
    }

    fn retired(&self) -> Interest {
        if self.armed {
            Interest::NONE
        } else {
            Interest::ENTER_PROGRAM
                | Interest::ENTER_STATEMENT
                | Interest::ENTER_EXPRESSION
                | Interest::EXIT_FUNCTION
        }
    }

    fn reset(&mut self) {
        self.printed = FxHashSet::default();
        self.active = self.armed;
        self.checked.clear();
    }

    fn enter_program(&mut self, _program: &mut Program<'a>, _cx: &mut Cx<'a, '_>) {
        self.checked.clear();
    }

    fn enter_statement(&mut self, statement: &mut Statement<'a>, _cx: &mut Cx<'a, '_>) {
        if let Statement::FunctionDeclaration(function) = statement {
            self.checked.enter(function);
        }
        let printed = &mut self.printed;
        printed_statement_positions(statement, |position| {
            immediate_call_spans(position, printed);
        });
    }

    fn enter_expression(&mut self, expr: &mut Expression<'a>, _cx: &mut Cx<'a, '_>) {
        if let Expression::FunctionExpression(function) = expr {
            self.checked.enter(function);
        }
        let printed = &mut self.printed;
        printed_positions(expr, |position| immediate_call_spans(position, printed));
    }

    fn exit_function(&mut self, node: &mut Function<'a>, _cx: &mut Cx<'a, '_>) {
        self.checked.exit(node);
    }

    fn requires_extended(&self) -> bool {
        true
    }

    fn exit_expression(&mut self, expr: &mut Expression<'a>, cx: &mut Cx<'a, '_>) {
        if matches!(expr, Expression::CallExpression(call) if foldable(call))
            && quotes_constant(cx.tcx, expr)
        {
            return;
        }
        let Expression::CallExpression(call) = expr else {
            return;
        };
        if !foldable(call) || self.printed.remove(&call.span) {
            return;
        }
        if !self.active {
            self.armed = true;
            cx.request_round();
            cx.walk_whole_round();
            return;
        }
        if self.checked.is_open()
            && !self
                .checked
                .give_up(Matches::default().expression(&call.callee))
        {
            return;
        }
        let Some(inlined) = replacement(call, cx) else {
            return;
        };
        *expr = inlined;
        cx.changed();
    }
}
