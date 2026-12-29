use oxc_ast::ast::*;
use oxc_span::{GetSpan, Span};
use oxc_syntax::operator::UnaryOperator;
use rustc_hash::FxHashSet;
use untwist_core::visit_js::{walk_js, VisitJs};

use super::integrity_guard::Guard;
use super::refs::{inside, Refs};

const CALLING_METHODS: [&str; 2] = ["call", "apply"];
const ARGUMENTS: &str = "arguments";

#[derive(Default)]
pub(super) struct HarmlessUses {
    names: FxHashSet<Span>,
    arguments: FxHashSet<Span>,
}

impl HarmlessUses {
    fn called(&mut self, callee: &Expression<'_>) {
        match callee.without_parentheses() {
            Expression::Identifier(id) => {
                self.names.insert(id.span);
            }
            Expression::StaticMemberExpression(member)
                if CALLING_METHODS.contains(&member.property.name.as_str()) =>
            {
                if let Expression::Identifier(id) = member.object.without_parentheses() {
                    self.names.insert(id.span);
                }
            }
            _ => {}
        }
    }

    fn spread(&mut self, argument: &Argument<'_>) {
        if let Argument::SpreadElement(spread) = argument {
            if let Expression::Identifier(id) = spread.argument.without_parentheses() {
                self.arguments.insert(id.span);
            }
        }
    }
}

impl<'a> VisitJs<'a> for HarmlessUses {
    untwist_core::hooks!(visit_call_expression, visit_unary_expression);

    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        self.called(&it.callee);
        it.arguments
            .iter()
            .for_each(|argument| self.spread(argument));
        walk_js::walk_call_expression(self, it);
    }

    fn visit_unary_expression(&mut self, it: &UnaryExpression<'a>) {
        if it.operator == UnaryOperator::Typeof {
            self.names.insert(it.argument.without_parentheses().span());
        }
        walk_js::walk_unary_expression(self, it);
    }
}

impl HarmlessUses {
    pub(super) fn of(program: &Program<'_>) -> Self {
        let mut uses = Self::default();
        uses.visit_program(program);
        uses
    }

    pub(super) fn only_call(&self, refs: &Refs<'_>, guard: &Guard, owner: Span) -> bool {
        let called = refs
            .of(guard.owner)
            .iter()
            .all(|found| inside(guard.cache, found.span) || self.names.contains(&found.span));
        let hands_itself_out = refs
            .all
            .iter()
            .filter(|(found, name)| *name == ARGUMENTS && inside(owner, found.span))
            .any(|(found, _)| !self.arguments.contains(&found.span));
        called && !hands_itself_out
    }
}
