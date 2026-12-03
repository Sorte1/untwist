use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_span::Span;
use oxc_syntax::symbol::SymbolId;
use untwist_core::pass::Cx;
use untwist_core::visit_js::VisitJs;

struct BranchReads<'s> {
    scoping: &'s Scoping,
    bindings: &'s [SymbolId; 2],
    depth: usize,
    found: Vec<Span>,
    unguarded: bool,
}

impl BranchReads<'_> {
    fn branch(&mut self, visit: impl FnOnce(&mut Self)) {
        self.depth += 1;
        visit(self);
        self.depth -= 1;
    }
}

impl<'a> VisitJs<'a> for BranchReads<'_> {
    untwist_core::hooks!(
        visit_if_statement,
        visit_conditional_expression,
        visit_logical_expression,
        visit_identifier_reference
    );

    fn visit_if_statement(&mut self, it: &IfStatement<'a>) {
        self.visit_expression(&it.test);
        self.branch(|scan| scan.visit_statement(&it.consequent));
        if let Some(alternate) = &it.alternate {
            self.branch(|scan| scan.visit_statement(alternate));
        }
    }

    fn visit_conditional_expression(&mut self, it: &ConditionalExpression<'a>) {
        self.visit_expression(&it.test);
        self.branch(|scan| scan.visit_expression(&it.consequent));
        self.branch(|scan| scan.visit_expression(&it.alternate));
    }

    fn visit_logical_expression(&mut self, it: &LogicalExpression<'a>) {
        self.visit_expression(&it.left);
        self.branch(|scan| scan.visit_expression(&it.right));
    }

    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        let Some(reference) = it.reference_id.get() else {
            return;
        };
        let reference = self.scoping.get_reference(reference);
        let named = reference
            .symbol_id()
            .is_some_and(|symbol| self.bindings.contains(&symbol));
        if !named {
            return;
        }
        match self.depth > 0 && reference.is_read() && !reference.is_write() {
            true => self.found.push(it.span),
            false => self.unguarded = true,
        }
    }
}

pub(crate) fn guarded_dispatch_reads(
    switch: &SwitchStatement<'_>,
    bindings: &[SymbolId; 2],
    own_references: usize,
    cx: &Cx<'_, '_>,
) -> Option<Vec<Span>> {
    if !cx.opts.unsafe_transforms || !crate::legacy_reach::speculates_escapes() {
        return None;
    }
    let scoping = cx.scoping();
    if bindings
        .iter()
        .any(|symbol| !scoping.symbol_redeclarations(*symbol).is_empty())
    {
        return None;
    }
    let mut reads = BranchReads {
        scoping,
        bindings,
        depth: 0,
        found: Vec::new(),
        unguarded: false,
    };
    for case in &switch.cases {
        reads.visit_statements(&case.consequent);
    }
    let total: usize = bindings
        .iter()
        .map(|symbol| scoping.get_resolved_reference_ids(*symbol).len())
        .sum();
    let accounted = reads.found.len() + own_references * bindings.len();
    (!reads.unguarded && !reads.found.is_empty() && total == accounted).then_some(reads.found)
}
