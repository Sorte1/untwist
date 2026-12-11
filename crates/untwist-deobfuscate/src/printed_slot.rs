use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_syntax::symbol::{SymbolFlags, SymbolId};
use oxc_traverse::{Ancestor, TraverseCtx};
use untwist_core::semantic::is_hoisted_block_function;

use crate::bindings::resolved_symbol;
use crate::callable_methods::{delegates, has, result, Kind};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Slot {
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
        self.result = method.flatten();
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
        Step::Continue
    }

    fn end(&mut self, ancestor: &Ancestor<'_, '_>) -> Step {
        let found = match ancestor {
            Ancestor::CallExpressionCallee(_) if self.known_method => {
                let pending = self.pending.unwrap_or(Slot::Plain);
                return self.resume(pending, self.result);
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
            _ if self.array => Slot::Plain,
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

pub(crate) fn slot(ctx: &TraverseCtx<'_, ()>, folded: &Expression<'_>, unsafe_lane: bool) -> Slot {
    let mut walk = Walk {
        nested: false,
        text: unsafe_lane && is_text(folded),
        known_method: false,
        array: false,
        result: None,
        unsafe_lane,
        pending: None,
    };
    for ancestor in ctx.ancestors() {
        match ancestor {
            Ancestor::ParenthesizedExpressionExpression(_)
            | Ancestor::ChainExpressionExpression(_) => {}
            other if prints_operand(&other) => walk.operand(&other),
            other => {
                if let Step::Done(found) = walk.end(&other) {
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

fn known_method(ancestor: &Ancestor<'_, '_>, text: bool, array: bool) -> Option<Option<Kind>> {
    let Ancestor::StaticMemberExpressionObject(parent) = ancestor else {
        return None;
    };
    let name = parent.property().name.as_str();
    let kind = match (
        text && has(Kind::Text, name),
        array && has(Kind::List, name),
    ) {
        (true, _) => Kind::Text,
        (_, true) => Kind::List,
        _ => return None,
    };
    Some((!delegates(name)).then(|| result(kind, name)).flatten())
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

pub(crate) fn destructures(pattern: &BindingPattern<'_>) -> bool {
    matches!(
        pattern,
        BindingPattern::ArrayPattern(_) | BindingPattern::ObjectPattern(_)
    )
}

pub(crate) fn destructures_target(target: &AssignmentTarget<'_>) -> bool {
    matches!(
        target,
        AssignmentTarget::ArrayAssignmentTarget(_) | AssignmentTarget::ObjectAssignmentTarget(_)
    )
}

pub(crate) fn callable(chosen: &Expression<'_>, scoping: &Scoping, script: bool) -> bool {
    match chosen.without_parentheses() {
        Expression::FunctionExpression(_)
        | Expression::ArrowFunctionExpression(_)
        | Expression::ClassExpression(_) => true,
        Expression::Identifier(id) => resolved_symbol(id, scoping)
            .is_some_and(|symbol| declared_function(symbol, scoping, script)),
        _ => false,
    }
}

pub(crate) fn constructible(chosen: &Expression<'_>) -> bool {
    match chosen.without_parentheses() {
        Expression::FunctionExpression(function) => !function.r#async && !function.generator,
        Expression::ClassExpression(_) => true,
        _ => false,
    }
}

fn declared_function(symbol: SymbolId, scoping: &Scoping, script: bool) -> bool {
    let flags = scoping.symbol_flags(symbol);
    let scope = scoping.symbol_scope_id(symbol);
    flags.contains(SymbolFlags::Function)
        && scoping.scope_flags(scope).is_var()
        && !(script && scope == scoping.root_scope_id())
        && !is_hoisted_block_function(scoping, symbol)
        && scoping.symbol_redeclarations(symbol).is_empty()
        && scoping
            .get_resolved_references(symbol)
            .all(|reference| !reference.is_write())
}
