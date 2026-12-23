use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_traverse::{Ancestor, TraverseCtx};

use crate::ast_util::global::{global_is_written, is_global_reference};
use crate::callable_methods::{delegates, has, result, Kind};

mod above;
mod spans;

use above::{Above, End};
pub use spans::quoted_reads;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Slot {
    Called,
    Constructed,
    Printed,
    Plain,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Folded {
    Text,
    Conditional,
    Other,
}

impl Folded {
    fn text(text: bool) -> Self {
        match text {
            true => Self::Text,
            false => Self::Other,
        }
    }

    fn of(expr: &Expression<'_>, unsafe_lane: bool) -> Self {
        match expr.without_parentheses() {
            Expression::ConditionalExpression(_) if !(unsafe_lane && is_text(expr)) => {
                Self::Conditional
            }
            _ => Self::text(unsafe_lane && is_text(expr)),
        }
    }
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
    fn operand<'k, 'a: 'k>(&mut self, above: &impl Above<'k, 'a>) {
        self.nested = true;
        let method = above
            .member_name()
            .and_then(|name| known_method(name, self.text, self.array));
        self.known_method = method.is_some();
        self.result = method.and_then(|method| method.result);
        self.delegated = method.and_then(|method| method.delegated);
        self.nullable = method.is_some_and(|method| method.nullable);
        self.text = self.text && above.stays_text();
        self.array = self.unsafe_lane && above.holds_elements();
    }

    fn spreads_array<'k, 'a: 'k>(&self, above: &impl Above<'k, 'a>) -> bool {
        self.array && !self.nullable && above.spreads()
    }

    fn spread(&mut self) {
        self.nested = true;
        self.text = false;
        self.known_method = false;
        self.array = false;
        self.result = None;
        self.delegated = None;
        self.nullable = false;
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

    fn end<'k, 'a: 'k>(&mut self, above: &impl Above<'k, 'a>, scoping: &Scoping) -> Step {
        let found = match above.end() {
            End::Called(arguments) if self.known_method => {
                let pending = self.pending.unwrap_or(Slot::Plain);
                let delegated = self
                    .delegated
                    .filter(|_| literal_first_argument(arguments, scoping));
                return self.resume(pending, self.result.or(delegated));
            }
            End::Called(_) | End::Tagged if !self.nested => {
                return self.resume(Slot::Called, None);
            }
            End::Called(_) | End::Tagged => Slot::Called,
            End::Constructed => Slot::Constructed,
            _ if self.array && !self.nullable => Slot::Plain,
            End::Printed => Slot::Printed,
            End::Plain => Slot::Plain,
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
    let folded = Folded::text(unsafe_lane && is_text(folded));
    walk_up(ctx.ancestors(), ctx.scoping(), folded, unsafe_lane)
}

pub fn position_slot(ctx: &TraverseCtx<'_, ()>, unsafe_lane: bool) -> Slot {
    walk_up(ctx.ancestors(), ctx.scoping(), Folded::Other, unsafe_lane)
}

fn walk_up<'k, 'a: 'k, A: Above<'k, 'a>>(
    ancestors: impl Iterator<Item = A>,
    scoping: &Scoping,
    folded: Folded,
    unsafe_lane: bool,
) -> Slot {
    let mut walk = Walk {
        nested: false,
        text: folded == Folded::Text,
        known_method: false,
        array: false,
        result: None,
        delegated: None,
        nullable: false,
        unsafe_lane,
        pending: None,
    };
    let mut above_it = ancestors.filter(|above| !above.transparent()).peekable();
    while folded == Folded::Conditional && above_it.next_if(Above::alternate).is_some() {
        walk.nested = true;
    }
    while let Some(above) = above_it.next() {
        if above.spreads() && above_it.peek().is_some_and(Above::holds_properties) {
            return walk.settle(Slot::Plain);
        }
        if walk.spreads_array(&above) && above_it.peek().is_some_and(Above::holds_elements) {
            walk.spread();
        } else if above.prints_operand() {
            walk.operand(&above);
        } else if let Step::Done(found) = walk.end(&above, scoping) {
            return found;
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
        && !global_is_written(scoping, "RegExp")
        && !new.arguments.is_empty()
        && new
            .arguments
            .iter()
            .all(|argument| matches!(argument, Argument::StringLiteral(_)))
}

fn known_method(name: &str, text: bool, array: bool) -> Option<Method> {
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
    let folded = Folded::of(expr, unsafe_lane);
    walk_up(ctx.ancestors(), ctx.scoping(), folded, unsafe_lane) != Slot::Plain
}

pub fn quoted(ctx: &TraverseCtx<'_, ()>) -> bool {
    position_slot(ctx, false) != Slot::Plain
}

pub fn quotes_conditional(ctx: &TraverseCtx<'_, ()>) -> bool {
    walk_up(ctx.ancestors(), ctx.scoping(), Folded::Conditional, false) != Slot::Plain
}

pub fn keys_an_iterated_object(ctx: &TraverseCtx<'_, ()>) -> bool {
    let mut above = ctx.ancestors().filter(|above| !above.transparent());
    above.next().is_some_and(|above| above.holds_properties())
        && above
            .find(|above| !above.prints_operand())
            .is_some_and(|above| above.iterated())
}

pub fn quotes_text(ctx: &TraverseCtx<'_, ()>, unsafe_lane: bool) -> bool {
    walk_up(
        ctx.ancestors(),
        ctx.scoping(),
        Folded::text(unsafe_lane),
        unsafe_lane,
    ) != Slot::Plain
}

pub fn quotes_chain(ctx: &TraverseCtx<'_, ()>, method: &str) -> bool {
    let mut above = ctx
        .ancestors()
        .filter(|above| !above.transparent())
        .peekable();
    while above
        .next_if(|member| member.member_name() == Some(method))
        .is_some()
    {
        let called = above
            .next()
            .is_some_and(|call| matches!(call.end(), End::Called(_)));
        if !called {
            return true;
        }
    }
    walk_up(above, ctx.scoping(), Folded::Other, false) != Slot::Plain
}

pub fn deleted(ctx: &TraverseCtx<'_, ()>) -> bool {
    ctx.ancestors()
        .find(|ancestor| !matches!(ancestor, Ancestor::ParenthesizedExpressionExpression(_)))
        .is_some_and(|ancestor| {
            matches!(ancestor, Ancestor::UnaryExpressionArgument(unary)
                if *unary.operator() == UnaryOperator::Delete)
        })
}

pub fn quotes_constant<'a>(ctx: &TraverseCtx<'a, ()>, expr: &Expression<'a>) -> bool {
    !in_computed_key(ctx.ancestors()) && prints(ctx, expr, true)
}

fn in_computed_key<'k, 'a: 'k, A: Above<'k, 'a>>(ancestors: impl Iterator<Item = A>) -> bool {
    ancestors
        .filter(|above| !above.wrapped())
        .find(|above| !above.adds())
        .is_some_and(|above| above.computed_key())
}
