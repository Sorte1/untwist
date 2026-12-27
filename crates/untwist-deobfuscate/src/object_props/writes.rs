use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_span::{GetSpan, Span};
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};
use untwist_core::ast_util::readonly::ObjectUses;
use untwist_core::semantic::is_rebound_only_by;
use untwist_core::visit_js::{walk_js, VisitJs};

#[derive(Clone, Copy)]
pub(super) struct Write {
    pub(super) whole: Span,
    pub(super) id: Span,
    target: Span,
}

impl Write {
    fn rebinds(&self) -> bool {
        self.id == self.target
    }

    pub(super) fn holds(&self, span: Span) -> bool {
        self.whole.start <= span.start && span.end <= self.whole.end
    }
}

struct WriteScan<'s> {
    scoping: &'s Scoping,
    found: FxHashMap<SymbolId, Vec<Write>>,
}

impl WriteScan<'_> {
    fn note(&mut self, whole: Span, target: Span, id: &IdentifierReference<'_>) {
        let symbol = id
            .reference_id
            .get()
            .and_then(|reference| self.scoping.get_reference(reference).symbol_id());
        if let Some(symbol) = symbol {
            let write = Write {
                whole,
                id: id.span,
                target,
            };
            self.found.entry(symbol).or_default().push(write);
        }
    }

    fn note_target(&mut self, whole: Span, target: &SimpleAssignmentTarget<'_>) {
        let object = match target {
            SimpleAssignmentTarget::AssignmentTargetIdentifier(id) => {
                return self.note(whole, id.span, id);
            }
            SimpleAssignmentTarget::StaticMemberExpression(member) => &member.object,
            SimpleAssignmentTarget::ComputedMemberExpression(member) => &member.object,
            _ => return,
        };
        if let Expression::Identifier(id) = object {
            self.note(whole, target.span(), id);
        }
    }
}

impl<'a> VisitJs<'a> for WriteScan<'_> {
    untwist_core::hooks!(visit_assignment_expression, visit_update_expression);

    fn visit_assignment_expression(&mut self, it: &AssignmentExpression<'a>) {
        if let Some(target) = it.left.as_simple_assignment_target() {
            self.note_target(it.span, target);
        }
        walk_js::walk_assignment_expression(self, it);
    }

    fn visit_update_expression(&mut self, it: &UpdateExpression<'a>) {
        self.note_target(it.span, &it.argument);
        walk_js::walk_update_expression(self, it);
    }
}

pub(super) struct Writes<'s> {
    scoping: &'s Scoping,
    found: FxHashMap<SymbolId, Vec<Write>>,
}

impl<'s> Writes<'s> {
    pub(super) fn of(program: &Program<'_>, scoping: &'s Scoping) -> Self {
        let mut scan = WriteScan {
            scoping,
            found: FxHashMap::default(),
        };
        scan.visit_program(program);
        Self {
            scoping,
            found: scan.found,
        }
    }

    pub(super) fn none(scoping: &'s Scoping) -> Self {
        Self {
            scoping,
            found: FxHashMap::default(),
        }
    }

    fn known(&self, symbol: SymbolId) -> &[Write] {
        self.found.get(&symbol).map_or(&[], Vec::as_slice)
    }

    pub(super) fn cover_every_rebinding(&self, symbol: SymbolId) -> bool {
        let rebindings = self.known(symbol).iter().filter(|write| write.rebinds());
        is_rebound_only_by(self.scoping, symbol, rebindings.count())
    }

    pub(super) fn covering(&self, symbol: SymbolId, uses: &ObjectUses) -> Option<Vec<Write>> {
        let changed: FxHashSet<Span> = uses.write_spans.iter().copied().collect();
        let (kept, members): (Vec<Write>, FxHashSet<Span>) = {
            let kept: Vec<Write> = self
                .known(symbol)
                .iter()
                .filter(|write| write.rebinds() || changed.contains(&write.target))
                .copied()
                .collect();
            let members = kept
                .iter()
                .filter(|write| !write.rebinds())
                .map(|write| write.target)
                .collect();
            (kept, members)
        };
        let is_complete = uses.writes as usize == uses.write_spans.len() && members == changed;
        is_complete.then_some(kept)
    }
}

pub(super) fn outermost(spans: FxHashSet<Span>) -> FxHashSet<Span> {
    let mut ordered: Vec<Span> = spans.into_iter().collect();
    ordered.sort_unstable_by_key(|span| (span.start, std::cmp::Reverse(span.end)));
    let mut kept: Vec<Span> = Vec::with_capacity(ordered.len());
    for span in ordered {
        if kept.last().is_none_or(|outer| span.end > outer.end) {
            kept.push(span);
        }
    }
    kept.into_iter().collect()
}
