use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_traverse::{Ancestor, TraverseCtx};

use crate::ast_util::global::is_global_reference;
use crate::callable_methods::{delegates, has, result, Kind};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Slot {
    Called,
    Constructed,
    Printed,
    Plain,
}

struct Walk {
    nested: bool,
    text: bool,
    known_method: bool,
    array: bool,
    result: Option<Kind>,
    delegated: Option<Kind>,
    nullable: bool,
    unsafe_lane: bool,
    pending: Option<Slot>,
}

enum Step {
    Continue,
    Done(Slot),
}

impl Walk {
    fn operand(&mut self, ancestor: &Ancestor<'_, '_>) {
        self.nested = true;
        let method = known_method(ancestor, self.text, self.array);
        self.known_method = method.is_some();
        self.result = method.and_then(|method| method.result);
        self.delegated = method.and_then(|method| method.delegated);
        self.nullable = method.is_some_and(|method| method.nullable);
        self.text = self.text && stays_text(ancestor);
        self.array = self.unsafe_lane && matches!(ancestor, Ancestor::ArrayExpressionElements(_));
    }

    fn resume(&mut self, pending: Slot, result: Option<Kind>) -> Step {
        self.pending = Some(pending);
        self.nested = true;
        self.text = result == Some(Kind::Text);
        self.array = result == Some(Kind::List);
        self.known_method = false;
        self.result = None;
        self.delegated = None;
        Step::Continue
    }

    fn end(&mut self, ancestor: &Ancestor<'_, '_>, scoping: &Scoping) -> Step {
        let found = match ancestor {
            Ancestor::CallExpressionCallee(call) if self.known_method => {
                let pending = self.pending.unwrap_or(Slot::Plain);
                let delegated = self
                    .delegated
                    .filter(|_| literal_first_argument(call.arguments(), scoping));
                return self.resume(pending, self.result.or(delegated));
            }
            Ancestor::CallExpressionCallee(_) | Ancestor::TaggedTemplateExpressionTag(_)
                if !self.nested =>
            {
                return self.resume(Slot::Called, None);
            }
            Ancestor::CallExpressionCallee(_) | Ancestor::TaggedTemplateExpressionTag(_) => {
                Slot::Called
            }
            Ancestor::NewExpressionCallee(_) => Slot::Constructed,
            _ if self.array && !self.nullable => Slot::Plain,
            other => direct(other),
        };
        Step::Done(self.settle(found))
    }

    fn settle(&self, found: Slot) -> Slot {
        match (found, self.nested) {
            (Slot::Plain, _) => self.pending.unwrap_or(Slot::Plain),
            (_, true) => Slot::Printed,
            (found, false) => found,
        }
    }
}

pub fn slot(ctx: &TraverseCtx<'_, ()>, folded: &Expression<'_>, unsafe_lane: bool) -> Slot {
    walk_up(ctx, unsafe_lane && is_text(folded), unsafe_lane)
}

pub fn position_slot(ctx: &TraverseCtx<'_, ()>, unsafe_lane: bool) -> Slot {
    walk_up(ctx, false, unsafe_lane)
}

fn walk_up(ctx: &TraverseCtx<'_, ()>, text: bool, unsafe_lane: bool) -> Slot {
    let mut walk = Walk {
        nested: false,
        text,
        known_method: false,
        array: false,
        result: None,
        delegated: None,
        nullable: false,
        unsafe_lane,
        pending: None,
    };
    for ancestor in ctx.ancestors() {
        match ancestor {
            Ancestor::ParenthesizedExpressionExpression(_)
            | Ancestor::ChainExpressionExpression(_) => {}
            other if prints_operand(&other) => walk.operand(&other),
            other => {
                if let Step::Done(found) = walk.end(&other, ctx.scoping()) {
                    return found;
                }
            }
        }
    }
    walk.settle(Slot::Plain)
}

fn is_text(expr: &Expression<'_>) -> bool {
    match expr.without_parentheses() {
        Expression::StringLiteral(_) | Expression::TemplateLiteral(_) => true,
        Expression::ConditionalExpression(conditional) => {
            is_text(&conditional.consequent) && is_text(&conditional.alternate)
        }
        Expression::LogicalExpression(logical) => is_text(&logical.left) && is_text(&logical.right),
        Expression::BinaryExpression(binary) => {
            binary.operator == BinaryOperator::Addition
                && (is_text(&binary.left) || is_text(&binary.right))
        }
        _ => false,
    }
}

fn stays_text(ancestor: &Ancestor<'_, '_>) -> bool {
    match ancestor {
        Ancestor::BinaryExpressionLeft(parent) => *parent.operator() == BinaryOperator::Addition,
        Ancestor::BinaryExpressionRight(parent) => *parent.operator() == BinaryOperator::Addition,
        Ancestor::LogicalExpressionLeft(parent) => is_text(parent.right()),
        Ancestor::LogicalExpressionRight(parent) => is_text(parent.left()),
        _ => false,
    }
}

fn member_name<'a>(ancestor: &Ancestor<'a, '_>) -> Option<&'a str> {
    match ancestor {
        Ancestor::StaticMemberExpressionObject(parent) => Some(parent.property().name.as_str()),
        Ancestor::ComputedMemberExpressionObject(parent) => match parent.expression() {
            Expression::StringLiteral(key) => key.value.as_str(),
            _ => None,
        },
        _ => None,
    }
}

#[derive(Clone, Copy)]
struct Method {
    result: Option<Kind>,
    delegated: Option<Kind>,
    nullable: bool,
}

fn literal_first_argument(arguments: &[Argument<'_>], scoping: &Scoping) -> bool {
    match arguments.first() {
        Some(Argument::StringLiteral(_) | Argument::RegExpLiteral(_)) => true,
        Some(Argument::NewExpression(new)) => built_regexp(new, scoping),
        _ => false,
    }
}

fn built_regexp(new: &NewExpression<'_>, scoping: &Scoping) -> bool {
    let Expression::Identifier(callee) = &new.callee else {
        return false;
    };
    callee.name == "RegExp"
        && is_global_reference(scoping, callee)
        && !new.arguments.is_empty()
        && new
            .arguments
            .iter()
            .all(|argument| matches!(argument, Argument::StringLiteral(_)))
}

fn known_method(ancestor: &Ancestor<'_, '_>, text: bool, array: bool) -> Option<Method> {
    let name = member_name(ancestor)?;
    let kind = match (
        text && has(Kind::Text, name),
        array && has(Kind::List, name),
    ) {
        (true, _) => Kind::Text,
        (_, true) => Kind::List,
        _ => return None,
    };
    let found = result(kind, name);
    let nullable = name == "match";
    Some(match delegates(name) {
        true => Method {
            result: None,
            delegated: found,
            nullable,
        },
        false => Method {
            result: found,
            delegated: None,
            nullable,
        },
    })
}

fn prints_operand(ancestor: &Ancestor<'_, '_>) -> bool {
    matches!(
        ancestor,
        Ancestor::StaticMemberExpressionObject(_)
            | Ancestor::ComputedMemberExpressionObject(_)
            | Ancestor::ComputedMemberExpressionExpression(_)
            | Ancestor::PrivateFieldExpressionObject(_)
            | Ancestor::LogicalExpressionLeft(_)
            | Ancestor::LogicalExpressionRight(_)
            | Ancestor::BinaryExpressionLeft(_)
            | Ancestor::BinaryExpressionRight(_)
            | Ancestor::PrivateInExpressionRight(_)
            | Ancestor::UnaryExpressionArgument(_)
            | Ancestor::SequenceExpressionExpressions(_)
            | Ancestor::ArrayExpressionElements(_)
            | Ancestor::TemplateLiteralExpressions(_)
            | Ancestor::ImportExpressionSource(_)
            | Ancestor::ImportExpressionOptions(_)
            | Ancestor::UpdateExpressionArgument(_)
            | Ancestor::AssignmentExpressionLeft(_)
            | Ancestor::ArrayAssignmentTargetElements(_)
            | Ancestor::ArrayAssignmentTargetRest(_)
            | Ancestor::AssignmentTargetRestTarget(_)
            | Ancestor::AssignmentTargetWithDefaultBinding(_)
    )
}

fn direct(ancestor: &Ancestor<'_, '_>) -> Slot {
    let printed = match ancestor {
        Ancestor::SpreadElementArgument(_) | Ancestor::ForOfStatementRight(_) => true,
        Ancestor::YieldExpressionArgument(parent) => *parent.delegate(),
        Ancestor::VariableDeclaratorInit(parent) => destructures(parent.id()),
        Ancestor::AssignmentPatternRight(parent) => destructures(parent.left()),
        Ancestor::FormalParameterInitializer(parent) => destructures(parent.pattern()),
        Ancestor::AssignmentExpressionRight(parent) => destructures_target(parent.left()),
        Ancestor::AssignmentTargetWithDefaultInit(parent) => destructures_target(parent.binding()),
        _ => false,
    };
    match printed {
        true => Slot::Printed,
        false => Slot::Plain,
    }
}

pub fn destructures(pattern: &BindingPattern<'_>) -> bool {
    matches!(
        pattern,
        BindingPattern::ArrayPattern(_) | BindingPattern::ObjectPattern(_)
    )
}

pub fn destructures_target(target: &AssignmentTarget<'_>) -> bool {
    matches!(
        target,
        AssignmentTarget::ArrayAssignmentTarget(_) | AssignmentTarget::ObjectAssignmentTarget(_)
    )
}

pub fn prints<'a>(ctx: &TraverseCtx<'a, ()>, expr: &Expression<'a>, unsafe_lane: bool) -> bool {
    slot(ctx, expr, unsafe_lane) != Slot::Plain
}

pub fn quotes_constant<'a>(ctx: &TraverseCtx<'a, ()>, expr: &Expression<'a>) -> bool {
    !in_computed_key(ctx) && prints(ctx, expr, true)
}

fn in_computed_key(ctx: &TraverseCtx<'_, ()>) -> bool {
    for ancestor in ctx.ancestors() {
        match ancestor {
            Ancestor::ParenthesizedExpressionExpression(_) => {}
            Ancestor::BinaryExpressionLeft(parent)
                if *parent.operator() == BinaryOperator::Addition => {}
            Ancestor::BinaryExpressionRight(parent)
                if *parent.operator() == BinaryOperator::Addition => {}
            other => return matches!(other, Ancestor::ComputedMemberExpressionExpression(_)),
        }
    }
    false
}
