use oxc_ast::ast::{
    ArrowFunctionExpression, AssignmentExpression, AssignmentOperator, Class, Expression, Function,
    IdentifierReference, IfStatement, MemberExpression, Statement, ThisExpression,
};
use oxc_span::Span;
use oxc_syntax::scope::ScopeFlags;
use untwist_core::visit_js::{walk_js, VisitJs};

use super::super::collect::FinalKey;
use super::gates::{Gate, Held, Own};
use crate::stack;

pub(super) struct Entry<'a> {
    pub(super) memo: &'a str,
    pub(super) key: Span,
    pub(super) container: Span,
    pub(super) is_write: bool,
}

pub(super) struct Uses<'c, 'a> {
    own: Own<'c, 'a>,
    ready: u32,
    memos: Vec<&'a str>,
    nested: usize,
    mentions: usize,
    explained: usize,
    reads_this: bool,
    pub(super) once: Vec<Gate<'a>>,
    pub(super) entries: Vec<Entry<'a>>,
}

impl<'c, 'a> Uses<'c, 'a> {
    pub(super) fn of(
        function: &Function<'a>,
        own: Own<'c, 'a>,
        (init, reset): (&Gate<'a>, Span),
        memos: Vec<&'a str>,
    ) -> Option<Self> {
        const MENTIONS_OF_THE_RESET: usize = 3;
        let body = function.body.as_ref()?;
        let mut uses = Self {
            own,
            ready: init.region.end.max(reset.end),
            memos,
            nested: 0,
            mentions: 0,
            explained: 1 + init.writes.len() + MENTIONS_OF_THE_RESET,
            reads_this: false,
            once: Vec::new(),
            entries: Vec::new(),
        };
        uses.nested(|uses| uses.visit_formal_parameters(&function.params));
        uses.visit_function_body(body);
        (uses.mentions == uses.explained && !uses.reads_this).then_some(uses)
    }

    fn nested(&mut self, walk: impl FnOnce(&mut Self)) {
        self.nested += 1;
        walk(self);
        self.nested -= 1;
    }

    fn is_ready(&self, at: Span) -> bool {
        self.nested == 0 && at.start >= self.ready
    }

    fn note_once(&mut self, gate: Option<Gate<'a>>) {
        let Some(gate) = gate else {
            return;
        };
        let [write] = &gate.writes[..] else {
            return;
        };
        if self.is_ready(gate.region) && write.held == Held::True {
            self.explained += 2;
            self.once.push(gate);
        }
    }

    fn note_call(&mut self, callee: &Expression<'a>) {
        let Some(peel) = self.own.peel(callee.as_member_expression()) else {
            return;
        };
        let is_helper = peel.segment.is_none()
            && matches!(peel.final_key, FinalKey::Static(key) if self.own.functions.contains(&key));
        self.explained += usize::from(is_helper && self.is_ready(peel.container_span));
    }

    fn note_entry(&mut self, member: Option<&MemberExpression<'a>>, is_write: bool) {
        let Some(peel) = self.own.peel(member) else {
            return;
        };
        let (Some(memo), FinalKey::Computed(key)) = (peel.segment, peel.final_key) else {
            return;
        };
        if self.memos.contains(&memo) && self.is_ready(peel.container_span) {
            self.explained += 1;
            self.entries.push(Entry {
                memo,
                key,
                container: peel.container_span,
                is_write,
            });
        }
    }

    fn note_expression(&mut self, it: &Expression<'a>) {
        match it {
            Expression::CallExpression(node) => self.note_call(&node.callee),
            Expression::LogicalExpression(node) => self.note_once(self.own.gate_of_and(node)),
            other => self.note_entry(other.as_member_expression(), false),
        }
    }
}

impl<'a> VisitJs<'a> for Uses<'_, 'a> {
    untwist_core::hooks!(
        visit_expression,
        visit_statement,
        visit_if_statement,
        visit_assignment_expression,
        visit_function,
        visit_arrow_function_expression,
        visit_class,
        visit_this_expression,
        visit_identifier_reference
    );

    fn visit_expression(&mut self, it: &Expression<'a>) {
        stack::maybe_grow_dyn(&mut || {
            self.note_expression(it);
            walk_js::walk_expression(self, it);
        });
    }

    fn visit_statement(&mut self, it: &Statement<'a>) {
        stack::maybe_grow_dyn(&mut || walk_js::walk_statement(self, it));
    }

    fn visit_if_statement(&mut self, it: &IfStatement<'a>) {
        self.note_once(self.own.gate_of_if(it));
        walk_js::walk_if_statement(self, it);
    }

    fn visit_assignment_expression(&mut self, it: &AssignmentExpression<'a>) {
        if it.operator == AssignmentOperator::Assign {
            self.note_entry(it.left.as_member_expression(), true);
        }
        walk_js::walk_assignment_expression(self, it);
    }

    fn visit_function(&mut self, it: &Function<'a>, flags: ScopeFlags) {
        self.nested(|uses| walk_js::walk_function(uses, it, flags));
    }

    fn visit_arrow_function_expression(&mut self, it: &ArrowFunctionExpression<'a>) {
        self.nested(|uses| walk_js::walk_arrow_function_expression(uses, it));
    }

    fn visit_class(&mut self, it: &Class<'a>) {
        self.nested(|uses| walk_js::walk_class(uses, it));
    }

    fn visit_this_expression(&mut self, _it: &ThisExpression) {
        self.reads_this = true;
    }

    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        self.mentions += usize::from(it.name.as_str() == self.own.name);
    }
}
