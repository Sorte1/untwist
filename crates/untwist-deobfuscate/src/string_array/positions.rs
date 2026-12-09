use super::*;
use crate::printed_chain::{links, links_under, method_callee};

const CHAIN_LIMIT: usize = 16;

#[derive(Clone, PartialEq, Eq, Debug)]
pub(super) enum CalleeKey {
    Name(String),
    Read(Span),
    Unknown,
}

#[derive(Clone)]
enum Use {
    Value,
    Called,
    MethodBase(CalleeKey),
    Outer(Vec<CalleeKey>),
}

struct Positions<'t> {
    targets: &'t [Span],
    found: FxHashSet<Span>,
    called: FxHashSet<Span>,
    method_bases: FxHashMap<Span, CalleeKey>,
    outer: FxHashMap<Span, Vec<CalleeKey>>,
    walked: FxHashSet<usize>,
    using: Use,
}

#[derive(Default)]
pub(super) struct Consumed {
    pub(super) any: FxHashSet<Span>,
    pub(super) called: FxHashSet<Span>,
    pub(super) method_bases: FxHashMap<Span, CalleeKey>,
    pub(super) outer: FxHashMap<Span, Vec<CalleeKey>>,
}

fn member_of<'k, 'a>(expr: &'k Expression<'a>) -> Option<&'k MemberExpression<'a>> {
    expr.without_parentheses().as_member_expression()
}

fn callee_key(member: &MemberExpression<'_>) -> CalleeKey {
    match member {
        MemberExpression::StaticMemberExpression(member) => {
            CalleeKey::Name(member.property.name.to_string())
        }
        MemberExpression::ComputedMemberExpression(member) => {
            match member.expression.without_parentheses() {
                Expression::StringLiteral(text) => text
                    .value
                    .as_str()
                    .map_or(CalleeKey::Unknown, |name| CalleeKey::Name(name.to_string())),
                other => CalleeKey::Read(other.span()),
            }
        }
        MemberExpression::PrivateFieldExpression(_) => CalleeKey::Unknown,
    }
}

impl Positions<'_> {
    fn consumes_as(&mut self, using: Use, expr: &Expression<'_>) {
        let before = std::mem::replace(&mut self.using, using);
        self.consumes(expr);
        self.using = before;
    }

    fn consumes_links<'k, 'a>(&mut self, chain: impl Iterator<Item = &'k Expression<'a>>)
    where
        'a: 'k,
    {
        for link in chain {
            if !self.walked.insert(std::ptr::from_ref(link) as usize) {
                break;
            }
            self.consumes_as(Use::Called, link);
        }
    }

    fn consumes_called(&mut self, expr: &Expression<'_>) {
        self.consumes_links(links(expr));
    }

    fn consumes_printed_under(&mut self, expr: &Expression<'_>) {
        self.consumes_links(links_under(expr));
    }

    fn consumes_method_call(&mut self, callee: &Expression<'_>) {
        let Some(member) = member_of(callee) else {
            self.consumes_called(callee);
            return;
        };
        self.consumes_as(Use::Called, callee);
        let mut after = vec![callee_key(member)];
        self.consumes_as(Use::MethodBase(after[0].clone()), member.object());
        let mut base = member.object();
        while let Some(inner) = method_callee(base).filter(|_| after.len() < CHAIN_LIMIT) {
            self.consumes_as(Use::Outer(after.clone()), inner.object());
            after.insert(0, callee_key(inner));
            base = inner.object();
        }
        self.consumes_printed_under(base);
    }

    fn records(&mut self, span: Span) {
        match &self.using {
            Use::Value => {}
            Use::Called => {
                self.called.insert(span);
            }
            Use::MethodBase(key) => {
                self.method_bases.insert(span, key.clone());
            }
            Use::Outer(after) => {
                let longer = self
                    .outer
                    .get(&span)
                    .is_none_or(|known| known.len() < after.len());
                if longer {
                    self.outer.insert(span, after.clone());
                }
            }
        }
    }

    fn covers(&self, span: Span) -> bool {
        let at = self
            .targets
            .partition_point(|target| target.start < span.start);
        self.targets
            .get(at)
            .is_some_and(|target| target.end <= span.end)
    }

    fn consumes(&mut self, expr: &Expression<'_>) {
        match expr {
            Expression::ParenthesizedExpression(inner) => self.consumes(&inner.expression),
            Expression::SequenceExpression(sequence) => {
                if let Some(last) = sequence.expressions.last() {
                    self.consumes(last);
                }
            }
            Expression::ConditionalExpression(conditional) => {
                self.consumes(&conditional.consequent);
                self.consumes(&conditional.alternate);
            }
            Expression::LogicalExpression(logical) => {
                self.consumes(&logical.left);
                self.consumes(&logical.right);
            }
            other => {
                let span = other.span();
                let known = self
                    .targets
                    .binary_search_by_key(&(span.start, span.end), |target| {
                        (target.start, target.end)
                    })
                    .is_ok();
                if known {
                    self.found.insert(span);
                    self.records(span);
                }
            }
        }
    }
}

impl<'a> untwist_core::visit_js::VisitJs<'a> for Positions<'_> {
    untwist_core::hooks!(
        visit_statement,
        visit_expression,
        visit_call_expression,
        visit_new_expression,
        visit_tagged_template_expression,
        visit_member_expression,
        visit_spread_element,
        visit_for_of_statement,
        visit_yield_expression,
        visit_variable_declarator,
        visit_assignment_expression
    );

    fn visit_statement(&mut self, it: &Statement<'a>) {
        if self.covers(it.span()) {
            untwist_core::visit_js::walk_js::walk_statement(self, it);
        }
    }

    fn visit_expression(&mut self, it: &Expression<'a>) {
        if self.covers(it.span()) {
            untwist_core::visit_js::walk_js::walk_expression(self, it);
        }
    }

    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        self.consumes_method_call(&it.callee);
        untwist_core::visit_js::walk_js::walk_call_expression(self, it);
    }

    fn visit_new_expression(&mut self, it: &NewExpression<'a>) {
        self.consumes_called(&it.callee);
        untwist_core::visit_js::walk_js::walk_new_expression(self, it);
    }

    fn visit_tagged_template_expression(&mut self, it: &TaggedTemplateExpression<'a>) {
        self.consumes_called(&it.tag);
        untwist_core::visit_js::walk_js::walk_tagged_template_expression(self, it);
    }

    fn visit_member_expression(&mut self, it: &MemberExpression<'a>) {
        self.consumes(it.object());
        untwist_core::visit_js::walk_js::walk_member_expression(self, it);
    }

    fn visit_spread_element(&mut self, it: &SpreadElement<'a>) {
        self.consumes(&it.argument);
        self.consumes_printed_under(&it.argument);
        untwist_core::visit_js::walk_js::walk_spread_element(self, it);
    }

    fn visit_for_of_statement(&mut self, it: &ForOfStatement<'a>) {
        self.consumes(&it.right);
        self.consumes_printed_under(&it.right);
        untwist_core::visit_js::walk_js::walk_for_of_statement(self, it);
    }

    fn visit_yield_expression(&mut self, it: &YieldExpression<'a>) {
        if let (true, Some(argument)) = (it.delegate, it.argument.as_ref()) {
            self.consumes(argument);
            self.consumes_printed_under(argument);
        }
        untwist_core::visit_js::walk_js::walk_yield_expression(self, it);
    }

    fn visit_variable_declarator(&mut self, it: &VariableDeclarator<'a>) {
        let pattern = !matches!(it.id, BindingPattern::BindingIdentifier(_));
        if let (true, Some(init)) = (pattern, it.init.as_ref()) {
            self.consumes(init);
            self.consumes_printed_under(init);
        }
        untwist_core::visit_js::walk_js::walk_variable_declarator(self, it);
    }

    fn visit_assignment_expression(&mut self, it: &AssignmentExpression<'a>) {
        if matches!(
            it.left,
            AssignmentTarget::ArrayAssignmentTarget(_)
                | AssignmentTarget::ObjectAssignmentTarget(_)
        ) {
            self.consumes(&it.right);
            self.consumes_printed_under(&it.right);
        }
        untwist_core::visit_js::walk_js::walk_assignment_expression(self, it);
    }
}

pub(super) fn reads_not_values(program: &Program<'_>, reads: &[Span]) -> FxHashSet<Span> {
    consumed_reads(program, reads).any
}

pub(super) fn consumed_reads(program: &Program<'_>, reads: &[Span]) -> Consumed {
    if reads.is_empty() {
        return Consumed::default();
    }
    let mut targets = reads.to_vec();
    targets.sort_unstable_by_key(|span| (span.start, span.end));
    let mut positions = Positions {
        targets: &targets,
        found: FxHashSet::default(),
        called: FxHashSet::default(),
        method_bases: FxHashMap::default(),
        outer: FxHashMap::default(),
        walked: FxHashSet::default(),
        using: Use::Value,
    };
    untwist_core::visit_js::VisitJs::visit_program(&mut positions, program);
    Consumed {
        any: positions.found,
        called: positions.called,
        method_bases: positions.method_bases,
        outer: positions.outer,
    }
}
