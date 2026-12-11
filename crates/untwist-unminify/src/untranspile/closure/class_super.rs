use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_span::Span;
use oxc_syntax::operator::{AssignmentOperator, BinaryOperator, LogicalOperator};
use oxc_syntax::scope::ScopeFlags;
use oxc_syntax::symbol::SymbolId;
use untwist_core::visit_js::{walk_js, VisitJs};

use super::chain::resolves_to;
use super::class_inlined::Forwarded;
use super::class_shape::{global_named, is_symbol};
use super::global::is_site;
use super::iterate::unsequenced;
use super::runtime::{Key, Runtime};

const ERRORS: [&str; 7] = [
    "Error",
    "TypeError",
    "RangeError",
    "SyntaxError",
    "ReferenceError",
    "EvalError",
    "URIError",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Parent {
    Symbol(SymbolId),
    Global(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SuperPlan {
    Base,
    Default,
    Call {
        at: usize,
        call: Span,
        forwards: bool,
    },
    ErrorCopy {
        at: usize,
    },
    Inlined(Forwarded),
}

pub fn parent_of(expression: &Expression<'_>, scoping: &Scoping) -> Option<Parent> {
    let Expression::Identifier(id) = expression.without_parentheses() else {
        return None;
    };
    let symbol = id
        .reference_id
        .get()
        .map(|reference| scoping.get_reference(reference).symbol_id());
    match symbol {
        Some(Some(symbol)) => Some(Parent::Symbol(symbol)),
        Some(None) => Some(Parent::Global(id.name.to_string())),
        None => None,
    }
}

pub fn is_parent(expression: &Expression<'_>, parent: &Parent, scoping: &Scoping) -> bool {
    match parent {
        Parent::Symbol(symbol) => is_symbol(expression, *symbol, scoping),
        Parent::Global(name) => global_named(expression, name, scoping),
    }
}

fn is_arguments(expression: &Expression<'_>, scoping: &Scoping) -> bool {
    global_named(expression, "arguments", scoping)
}

fn is_this(argument: Option<&Argument<'_>>) -> bool {
    matches!(argument, Some(Argument::ThisExpression(_)))
}

fn this_member(expression: &Expression<'_>, name: &str) -> bool {
    matches!(expression.without_parentheses(),
        Expression::StaticMemberExpression(member)
            if !member.optional
                && member.property.name.as_str() == name
                && matches!(member.object.without_parentheses(), Expression::ThisExpression(_)))
}

fn member_of(expression: &Expression<'_>, symbol: SymbolId, name: &str, scoping: &Scoping) -> bool {
    matches!(expression.without_parentheses(),
        Expression::StaticMemberExpression(member)
            if !member.optional
                && member.property.name.as_str() == name
                && is_symbol(&member.object, symbol, scoping))
}

pub fn parent_call<'k, 'a>(
    expression: &'k Expression<'a>,
    parent: &Parent,
    scoping: &Scoping,
) -> Option<(&'k CallExpression<'a>, bool)> {
    let Expression::CallExpression(call) = expression.without_parentheses() else {
        return None;
    };
    let Expression::StaticMemberExpression(callee) = call.callee.without_parentheses() else {
        return None;
    };
    if call.optional || callee.optional || !is_this(call.arguments.first()) {
        return None;
    }
    if arguments_touch_this(call) {
        return None;
    }
    if !is_parent(&callee.object, parent, scoping) {
        return None;
    }
    match callee.property.name.as_str() {
        "call" => Some((call, false)),
        "apply" => match call.arguments.as_slice() {
            [_, Argument::Identifier(_)] => call.arguments[1]
                .as_expression()
                .is_some_and(|argument| is_arguments(argument, scoping))
                .then_some((call, true)),
            _ => None,
        },
        _ => None,
    }
}

fn expression_of<'k, 'a>(statement: &'k Statement<'a>) -> Option<&'k Expression<'a>> {
    match statement {
        Statement::ExpressionStatement(statement) => {
            Some(statement.expression.without_parentheses())
        }
        _ => None,
    }
}

fn default_forward(
    ctor: &Function<'_>,
    parent: &Parent,
    construct: Option<&Key>,
    runtime: &Runtime,
    scoping: &Scoping,
) -> bool {
    let (Some(key), Some(body)) = (construct, ctor.body.as_ref()) else {
        return false;
    };
    let [Statement::ReturnStatement(ret)] = body.statements.as_slice() else {
        return false;
    };
    let Some(Expression::CallExpression(call)) =
        ret.argument.as_ref().map(Expression::without_parentheses)
    else {
        return false;
    };
    let site =
        unsequenced(&call.callee).is_some_and(|callee| is_site(callee, key, runtime, scoping));
    let arguments: Option<Vec<&Expression<'_>>> =
        call.arguments.iter().map(Argument::as_expression).collect();
    let fits = matches!(arguments.as_deref(), Some([target, list, new_target])
        if is_parent(target, parent, scoping)
            && is_arguments(list, scoping)
            && this_member(new_target, "constructor"));
    ctor.params.items.is_empty() && ctor.params.rest.is_none() && site && !call.optional && fits
}

fn error_copy(statements: &[Statement<'_>], at: usize, parent: &Parent, scoping: &Scoping) -> bool {
    let Parent::Global(name) = parent else {
        return false;
    };
    let [first, second, third] = statements.get(at..at + 3).unwrap_or_default() else {
        return false;
    };
    let Some(Expression::AssignmentExpression(assign)) = expression_of(first) else {
        return false;
    };
    let AssignmentTarget::AssignmentTargetIdentifier(copy) = &assign.left else {
        return false;
    };
    let Some(copy) = copy
        .reference_id
        .get()
        .and_then(|reference| scoping.get_reference(reference).symbol_id())
    else {
        return false;
    };
    let call_ok = assign.operator == AssignmentOperator::Assign
        && parent_call(&assign.right, parent, scoping).is_some_and(|(_, forwards)| !forwards);
    let message_ok = matches!(expression_of(second), Some(Expression::AssignmentExpression(message))
        if message.operator == AssignmentOperator::Assign
            && matches!(&message.left, AssignmentTarget::StaticMemberExpression(target)
                if target.property.name.as_str() == "message"
                    && matches!(target.object, Expression::ThisExpression(_)))
            && member_of(&message.right, copy, "message", scoping));
    ERRORS.contains(&name.as_str())
        && call_ok
        && message_ok
        && stack_copy(third, copy, scoping)
        && only_in(copy, &statements[at..at + 3], scoping)
}

fn stack_copy(statement: &Statement<'_>, copy: SymbolId, scoping: &Scoping) -> bool {
    let Some(Expression::LogicalExpression(logical)) = expression_of(statement) else {
        return false;
    };
    let test = matches!(logical.left.without_parentheses(), Expression::BinaryExpression(binary)
        if binary.operator == BinaryOperator::In
            && matches!(&binary.left, Expression::StringLiteral(key) if key.value.as_str() == Some("stack"))
            && is_symbol(&binary.right, copy, scoping));
    let copy_ok = matches!(logical.right.without_parentheses(), Expression::AssignmentExpression(assign)
        if assign.operator == AssignmentOperator::Assign
            && matches!(&assign.left, AssignmentTarget::StaticMemberExpression(target)
                if target.property.name.as_str() == "stack"
                    && matches!(target.object, Expression::ThisExpression(_)))
            && member_of(&assign.right, copy, "stack", scoping));
    logical.operator == LogicalOperator::And && test && copy_ok
}

struct Count<'s> {
    symbol: SymbolId,
    scoping: &'s Scoping,
    found: usize,
}

impl<'a> VisitJs<'a> for Count<'_> {
    untwist_core::hooks!(visit_identifier_reference);

    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        if resolves_to(it, self.symbol, self.scoping) {
            self.found += 1;
        }
    }
}

fn only_in(symbol: SymbolId, statements: &[Statement<'_>], scoping: &Scoping) -> bool {
    let mut count = Count {
        symbol,
        scoping,
        found: 0,
    };
    for statement in statements {
        count.visit_statement(statement);
    }
    count.found == scoping.get_resolved_reference_ids(symbol).len()
}

#[derive(Default)]
struct Touches {
    this: bool,
    returns_value: bool,
    depth: u32,
}

impl<'a> VisitJs<'a> for Touches {
    untwist_core::hooks!(
        visit_this_expression,
        visit_super,
        visit_function,
        visit_arrow_function_expression,
        visit_class,
        visit_return_statement,
    );

    fn visit_this_expression(&mut self, _it: &ThisExpression) {
        self.this = true;
    }

    fn visit_super(&mut self, _it: &Super) {
        self.this = true;
    }

    fn visit_function(&mut self, it: &Function<'a>, flags: ScopeFlags) {
        self.depth += 1;
        walk_js::walk_function(self, it, flags);
        self.depth -= 1;
    }

    fn visit_arrow_function_expression(&mut self, it: &ArrowFunctionExpression<'a>) {
        self.depth += 1;
        walk_js::walk_arrow_function_expression(self, it);
        self.depth -= 1;
    }

    fn visit_class(&mut self, _it: &Class<'a>) {
        self.this = true;
    }

    fn visit_return_statement(&mut self, it: &ReturnStatement<'a>) {
        self.returns_value |= self.depth == 0 && it.argument.is_some();
        walk_js::walk_return_statement(self, it);
    }
}

fn touches(statements: &[Statement<'_>]) -> Touches {
    let mut touches = Touches::default();
    for statement in statements {
        touches.visit_statement(statement);
    }
    touches
}

fn arguments_touch_this(call: &CallExpression<'_>) -> bool {
    let mut touches = Touches::default();
    for argument in call.arguments.iter().skip(1) {
        touches.visit_argument(argument);
    }
    touches.this
}

pub fn returns_value(function: &Function<'_>) -> bool {
    function
        .body
        .as_ref()
        .is_some_and(|body| touches(&body.statements).returns_value)
}

fn super_at(statements: &[Statement<'_>], parent: &Parent, scoping: &Scoping) -> Option<SuperPlan> {
    let at = statements.iter().position(|statement| {
        expression_of(statement).is_some_and(|expression| match expression {
            Expression::AssignmentExpression(assign) => {
                parent_call(&assign.right, parent, scoping).is_some()
            }
            other => parent_call(other, parent, scoping).is_some(),
        })
    })?;
    let before = touches(&statements[..at]);
    if before.this || before.returns_value {
        return None;
    }
    if error_copy(statements, at, parent, scoping) {
        return Some(SuperPlan::ErrorCopy { at });
    }
    let (call, forwards) = parent_call(expression_of(&statements[at])?, parent, scoping)?;
    matches!(parent, Parent::Symbol(_)).then_some(SuperPlan::Call {
        at,
        call: call.span,
        forwards,
    })
}

pub fn plan(
    ctor: &Function<'_>,
    parent: Option<&Parent>,
    construct: Option<&Key>,
    runtime: &Runtime,
    scoping: &Scoping,
) -> Option<SuperPlan> {
    let Some(parent) = parent else {
        return Some(SuperPlan::Base);
    };
    if default_forward(ctor, parent, construct, runtime, scoping) {
        return Some(SuperPlan::Default);
    }
    if returns_value(ctor) {
        return None;
    }
    super_at(&ctor.body.as_ref()?.statements, parent, scoping)
}
