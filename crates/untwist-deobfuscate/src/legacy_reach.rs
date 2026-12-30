use std::cell::{Cell, RefCell, RefMut};
use std::hash::{Hash, Hasher};

use oxc_allocator::Allocator;
use oxc_ast::ast::{
    AssignmentTargetProperty, BindingIdentifier, CallExpression, Expression, IdentifierReference,
    ObjectProperty, Program,
};
use oxc_ast_visit::{VisitJs, VisitMut};
use oxc_semantic::Scoping;
use oxc_span::Span;
use oxc_str::Ident;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet, FxHasher};
use untwist_core::ast_util::rename::{unique_name_avoiding, Renames};
use untwist_core::ast_util::respan::{follow_spans, take_followed_spans};
use untwist_core::ast_util::shorthand::{
    walk_object_property_keeping_key, walk_target_keeping_key,
};
use untwist_core::ast_util::use_markers;
use untwist_core::semantic::scope_hazard;
use untwist_core::semantic::unbound::is_unbound_name;

use crate::mutants::deferred_legacy_reach_trusted;

#[derive(Clone, Debug, Default)]
pub(crate) struct Layered {
    pub(crate) names: Vec<String>,
    pub(crate) used: Option<Vec<String>>,
    pub(crate) points_to: bool,
    pub(crate) both_sites: bool,
    pub(crate) late_reads: Option<Vec<untwist_eval::object::ProtoRead>>,
    pub(crate) roots: Vec<String>,
    pub(crate) postponed: bool,
}

#[derive(Default)]
struct Deferral {
    rerunnable: bool,
    forbidden: bool,
    open: bool,
    pending: Vec<String>,
    layered: Vec<(String, Layered)>,
    postponed: Vec<Layered>,
    observations: Vec<Vec<String>>,
    unverified: bool,
    escapes_open: bool,
    escapes: Vec<Span>,
    escape_names: Vec<Vec<String>>,
    escape_names_opened: Vec<Vec<String>>,
    carries_names: bool,
    strips: Vec<Span>,
    strip_names: Vec<Vec<String>>,
    strip_names_opened: Vec<Vec<String>>,
    strips_failed: bool,
    strips_forbidden: bool,
    containers: Vec<Span>,
    containers_reprinted: bool,
    containers_reprinted_opened: bool,
    reached: bool,
    lazy_aliases: Vec<String>,
    guessed_last: bool,
    last_guesses_forbidden: bool,
    keyed_guesses: Vec<Span>,
    refuted_keyed: bool,
    machinery_left: bool,
    keyed_guesses_forbidden: bool,
}

thread_local! {
    static DEFERRAL: RefCell<Deferral> = RefCell::new(Deferral::default());
    static EDITS: Cell<u64> = const { Cell::new(0) };
    static LAST_RESORT: Cell<bool> = const { Cell::new(false) };
}

pub(crate) fn deferral_digest() -> u64 {
    let mut hasher = FxHasher::default();
    EDITS.with(Cell::get).hash(&mut hasher);
    untwist_core::ast_util::respan::respan_digest(&mut hasher);
    hasher.finish()
}

fn edit(deferral: &RefCell<Deferral>) -> RefMut<'_, Deferral> {
    EDITS.with(|edits| edits.set(edits.get().wrapping_add(1)));
    deferral.borrow_mut()
}

pub(crate) struct Stage {
    open: bool,
    pending: Vec<String>,
    layered: Vec<(String, Layered)>,
}

pub(crate) fn open_stage(on: bool) -> Stage {
    DEFERRAL.with(|deferral| {
        let mut deferral = edit(deferral);
        let open = on && deferral.rerunnable && !deferral.forbidden;
        Stage {
            open: std::mem::replace(&mut deferral.open, open),
            pending: std::mem::take(&mut deferral.pending),
            layered: std::mem::take(&mut deferral.layered),
        }
    })
}

impl Drop for Stage {
    fn drop(&mut self) {
        DEFERRAL.with(|deferral| {
            let mut deferral = edit(deferral);
            deferral.unverified |= !deferral.pending.is_empty();
            deferral.open = self.open;
            deferral.pending = std::mem::take(&mut self.pending);
            deferral.layered = std::mem::take(&mut self.layered);
        });
    }
}

pub(crate) struct EscapeStage {
    open: bool,
    escapes: Vec<Span>,
    followed: Vec<Span>,
}

pub(crate) fn open_escape_stage(on: bool) -> EscapeStage {
    DEFERRAL.with(|deferral| {
        let mut deferral = edit(deferral);
        let open = on && deferral.rerunnable && !deferral.forbidden;
        LAST_RESORT.set(false);
        deferral.machinery_left &= !on;
        EscapeStage {
            open: std::mem::replace(&mut deferral.escapes_open, open),
            escapes: std::mem::take(&mut deferral.escapes),
            followed: take_followed_spans(),
        }
    })
}

impl Drop for EscapeStage {
    fn drop(&mut self) {
        DEFERRAL.with(|deferral| {
            let mut deferral = edit(deferral);
            deferral.unverified |= !deferral.escapes.is_empty();
            deferral.escapes_open = self.open;
            deferral.escapes = std::mem::take(&mut self.escapes);
        });
        take_followed_spans();
        follow_spans(&self.followed);
    }
}

pub(crate) fn speculates_lazy_aliases() -> bool {
    DEFERRAL.with(|deferral| {
        let deferral = deferral.borrow();
        deferral.rerunnable && !deferral.forbidden
    })
}

pub(crate) fn defer_lazy_aliases(decoders: Vec<String>) {
    DEFERRAL.with(|deferral| edit(deferral).lazy_aliases.extend(decoders));
}

pub(crate) fn settle_lazy_aliases(program: &Program<'_>) {
    let decoders = DEFERRAL.with(|deferral| std::mem::take(&mut edit(deferral).lazy_aliases));
    if decoders.is_empty() {
        return;
    }
    let mut names = Names::default();
    names.visit_program(program);
    if decoders.iter().any(|name| names.present.contains(name)) {
        DEFERRAL.with(|deferral| edit(deferral).unverified = true);
    }
}

pub(crate) fn speculates_escapes() -> bool {
    DEFERRAL.with(|deferral| deferral.borrow().escapes_open)
}

pub(crate) fn awaits_a_last_resort() -> bool {
    LAST_RESORT.get() && !DEFERRAL.with(|deferral| deferral.borrow().last_guesses_forbidden)
}

pub(crate) fn await_a_last_resort(awaited: bool) {
    LAST_RESORT.set(awaited);
}

pub(crate) fn note_last_guess() {
    DEFERRAL.with(|deferral| edit(deferral).guessed_last = true);
}

pub fn guessed_last() -> bool {
    DEFERRAL.with(|deferral| deferral.borrow().guessed_last)
}

pub struct LastGuessesForbidden(bool);

impl LastGuessesForbidden {
    pub fn enter() -> Self {
        Self(
            DEFERRAL.with(|deferral| {
                std::mem::replace(&mut edit(deferral).last_guesses_forbidden, true)
            }),
        )
    }
}

impl Drop for LastGuessesForbidden {
    fn drop(&mut self) {
        DEFERRAL.with(|deferral| edit(deferral).last_guesses_forbidden = self.0);
    }
}

pub(crate) fn note_keyed_guess(uses: &[Span]) {
    DEFERRAL.with(|deferral| edit(deferral).keyed_guesses.extend_from_slice(uses));
}

pub fn refuted_keyed() -> bool {
    DEFERRAL.with(|deferral| deferral.borrow().refuted_keyed)
}

pub(crate) fn allows_keyed_guesses() -> bool {
    !DEFERRAL.with(|deferral| deferral.borrow().keyed_guesses_forbidden)
}

pub(crate) fn note_machinery_left() {
    DEFERRAL.with(|deferral| edit(deferral).machinery_left = true);
}

pub fn machinery_left() -> bool {
    DEFERRAL.with(|deferral| deferral.borrow().machinery_left)
}

pub struct KeyedGuessesForbidden(bool);

impl KeyedGuessesForbidden {
    pub fn enter() -> Self {
        Self(
            DEFERRAL.with(|deferral| {
                std::mem::replace(&mut edit(deferral).keyed_guesses_forbidden, true)
            }),
        )
    }
}

impl Drop for KeyedGuessesForbidden {
    fn drop(&mut self) {
        DEFERRAL.with(|deferral| edit(deferral).keyed_guesses_forbidden = self.0);
    }
}

pub(crate) fn defer_escapes(decoders: &[Span]) {
    DEFERRAL.with(|deferral| edit(deferral).escapes.extend_from_slice(decoders));
    follow_spans(decoders);
}

#[derive(Clone, Copy, Debug)]
enum Mark {
    Symbol(SymbolId),
    Reference(Span),
}

struct Surviving<'s> {
    spans: &'s [Span],
    scoping: Option<&'s Scoping>,
    found: Vec<Survivor>,
    unnamed: bool,
}

impl<'s> Surviving<'s> {
    fn new(spans: &'s [Span], scoping: Option<&'s Scoping>) -> Self {
        Self {
            spans,
            scoping,
            found: Vec::new(),
            unnamed: false,
        }
    }

    fn note(&mut self, span: Span, name: &str, mark: Option<Mark>) {
        if self.spans.contains(&span) {
            self.found.push((vec![name.to_string()], mark));
        }
    }

    fn mark(&self, it: &IdentifierReference<'_>) -> Option<Mark> {
        let scoping = self.scoping?;
        let reference = scoping.get_reference(it.reference_id.get()?);
        Some(match reference.symbol_id() {
            Some(symbol) => Mark::Symbol(symbol),
            None => Mark::Reference(it.span),
        })
    }
}

impl<'a> VisitJs<'a> for Surviving<'_> {
    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        let mark = self.mark(it);
        self.note(it.span, it.name.as_str(), mark);
    }

    fn visit_binding_identifier(&mut self, it: &BindingIdentifier<'a>) {
        let mark = it.symbol_id.get().map(Mark::Symbol);
        self.note(it.span, it.name.as_str(), mark);
    }

    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        if self.spans.contains(&it.span) {
            match &it.callee {
                Expression::Identifier(callee) => {
                    let mark = self.mark(callee);
                    self.found.push((vec![callee.name.to_string()], mark));
                }
                _ => self.unnamed = true,
            }
        }
        oxc_ast_visit::walk_js::walk_call_expression(self, it);
    }
}

#[derive(Default)]
struct Names {
    present: FxHashSet<String>,
}

impl<'a> VisitJs<'a> for Names {
    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        self.present.insert(it.name.to_string());
    }

    fn visit_binding_identifier(&mut self, it: &BindingIdentifier<'a>) {
        self.present.insert(it.name.to_string());
    }
}

type Survivor = (Vec<String>, Option<Mark>);

fn surviving_names(
    (program, scoping): (&Program<'_>, &Scoping),
    escapes: &[Span],
) -> Option<Vec<Survivor>> {
    let mut surviving = Surviving::new(escapes, Some(scoping));
    surviving.visit_program(program);
    for symbol in scoping.symbol_ids() {
        let span = scoping.symbol_span(symbol);
        if !escapes.contains(&span) || scoping.symbol_name(symbol).is_empty() {
            continue;
        }
        let mut group = vec![scoping.symbol_name(symbol).to_string()];
        if let Some(text) = program
            .source_text
            .get(span.start as usize..span.end as usize)
        {
            group.push(text.to_string());
        }
        surviving.found.push((group, Some(Mark::Symbol(symbol))));
    }
    (!surviving.unnamed).then_some(surviving.found)
}

const ESCAPE_MARK: &str = "untwist_escape";

struct ReferenceMarks<'a, 'm> {
    marks: &'m FxHashMap<Span, Ident<'a>>,
    alloc: &'a Allocator,
    count: usize,
}

impl<'a> VisitMut<'a> for ReferenceMarks<'a, '_> {
    fn visit_identifier_reference(&mut self, it: &mut IdentifierReference<'a>) {
        if let Some(mark) = self.marks.get(&it.span) {
            it.name = *mark;
            self.count += 1;
        }
    }

    fn visit_assignment_target_property(&mut self, it: &mut AssignmentTargetProperty<'a>) {
        let alloc = self.alloc;
        walk_target_keeping_key(self, it, alloc);
    }

    fn visit_object_property(&mut self, it: &mut ObjectProperty<'a>) {
        let alloc = self.alloc;
        walk_object_property_keeping_key(self, it, alloc);
    }
}

#[derive(Default)]
struct Marks<'a> {
    symbols: FxHashMap<SymbolId, Ident<'a>>,
    references: FxHashMap<Span, Ident<'a>>,
    reserved: FxHashSet<String>,
}

impl<'a> Marks<'a> {
    fn fresh(&mut self, scoping: &Scoping, alloc: &'a Allocator) -> Option<Ident<'a>> {
        let mark = unique_name_avoiding(ESCAPE_MARK, scoping, &self.reserved, &alloc)?;
        self.reserved.insert(mark.to_string());
        Some(mark)
    }

    fn of(&mut self, mark: Mark, scoping: &Scoping, alloc: &'a Allocator) -> Option<Ident<'a>> {
        match mark {
            Mark::Symbol(symbol) => {
                let markable = scoping.symbol_scope_id(symbol) != scoping.root_scope_id()
                    && !is_unbound_name(scoping.symbol_name(symbol));
                if !markable {
                    return None;
                }
                if let Some(found) = self.symbols.get(&symbol) {
                    return Some(*found);
                }
                let fresh = self.fresh(scoping, alloc)?;
                self.symbols.insert(symbol, fresh);
                Some(fresh)
            }
            Mark::Reference(span) => {
                if let Some(found) = self.references.get(&span) {
                    return Some(*found);
                }
                let fresh = self.fresh(scoping, alloc)?;
                self.references.insert(span, fresh);
                Some(fresh)
            }
        }
    }
}

fn marked_survivors<'a>(
    (program, scoping): (&mut Program<'a>, &Scoping),
    alloc: &'a Allocator,
    survivors: Vec<Survivor>,
) -> Vec<Vec<String>> {
    if scope_hazard(scoping).is_some() {
        return survivors.into_iter().map(|(group, _)| group).collect();
    }
    let mut marks = Marks::default();
    let mut groups = Vec::with_capacity(survivors.len());
    for (group, mark) in survivors {
        match mark.and_then(|mark| marks.of(mark, scoping, alloc)) {
            Some(mark) => groups.push(vec![mark.to_string()]),
            None => groups.push(group),
        }
    }
    let mut renames = Renames::new();
    for (symbol, mark) in &marks.symbols {
        renames.insert(*symbol, *mark);
    }
    let renamed = match renames.is_empty() {
        true => true,
        false => renames.apply(program, scoping, &alloc) > 0,
    };
    let mut references = ReferenceMarks {
        marks: &marks.references,
        alloc,
        count: 0,
    };
    if !marks.references.is_empty() {
        references.visit_program(program);
    }
    if !renamed || references.count < marks.references.len() {
        DEFERRAL.with(|deferral| edit(deferral).unverified = true);
    }
    groups
}

pub(crate) fn settle_escapes<'a>(
    program: &mut Program<'a>,
    scoping: &Scoping,
    alloc: &'a Allocator,
) {
    let (mut escapes, carried, carries) = DEFERRAL.with(|deferral| {
        let mut deferral = edit(deferral);
        (
            std::mem::take(&mut deferral.escapes),
            std::mem::take(&mut deferral.escape_names),
            deferral.carries_names,
        )
    });
    if escapes.is_empty() && carried.is_empty() {
        return;
    }
    if !escapes.is_empty() {
        escapes.extend(take_followed_spans());
    }
    let Some(mut survivors) = surviving_names((program, scoping), &escapes) else {
        DEFERRAL.with(|deferral| edit(deferral).unverified = true);
        return;
    };
    let mut names = Names::default();
    names.visit_program(program);
    let present = |group: &Vec<String>| group.iter().any(|name| names.present.contains(name));
    survivors.retain(|(group, _)| present(group));
    let keyed = DEFERRAL.with(|deferral| std::mem::take(&mut edit(deferral).keyed_guesses));
    if !keyed.is_empty() {
        let kept = surviving_names((program, scoping), &keyed)
            .is_none_or(|kept| kept.iter().any(|(group, _)| present(group)));
        DEFERRAL.with(|deferral| edit(deferral).refuted_keyed |= kept);
    }
    let carried: Vec<Vec<String>> = carried.into_iter().filter(present).collect();
    if survivors.is_empty() && carried.is_empty() {
        return;
    }
    if !carries {
        DEFERRAL.with(|deferral| edit(deferral).unverified = true);
        return;
    }
    let mut pending = marked_survivors((program, scoping), alloc, survivors);
    pending.extend(carried);
    DEFERRAL.with(|deferral| edit(deferral).escape_names = pending);
}

pub fn settle_late_escapes(program: &Program<'_>, protections_ran: bool) {
    let (names, strips) = DEFERRAL.with(|deferral| {
        let mut deferral = edit(deferral);
        let strips = match protections_ran {
            true => std::mem::take(&mut deferral.strips),
            false => Vec::new(),
        };
        (std::mem::take(&mut deferral.escape_names), strips)
    });
    if !names.is_empty() {
        let mut present = Names::default();
        present.visit_program(program);
        let kept: Vec<Vec<String>> = names
            .into_iter()
            .filter(|group| group.iter().any(|name| present.present.contains(name)))
            .collect();
        DEFERRAL.with(|deferral| edit(deferral).escape_names = kept);
    }
    if protections_ran {
        settle_strips(program, &strips);
    }
}

fn settle_strips(program: &Program<'_>, strips: &[Span]) {
    let carried = DEFERRAL.with(|deferral| !deferral.borrow().strip_names.is_empty());
    if strips.is_empty() && !carried {
        return;
    }
    let mut surviving = Surviving::new(strips, None);
    surviving.visit_program(program);
    if surviving.unnamed {
        DEFERRAL.with(|deferral| edit(deferral).strips_failed = true);
        return;
    }
    let mut present = Names::default();
    present.visit_program(program);
    DEFERRAL.with(|deferral| {
        let mut deferral = edit(deferral);
        let mut names = std::mem::take(&mut deferral.strip_names);
        names.extend(surviving.found.into_iter().map(|(group, _)| group));
        names.retain(|group| group.iter().any(|name| present.present.contains(name)));
        deferral.strip_names = names;
    });
}

pub fn abandon_strips() {
    DEFERRAL.with(|deferral| {
        let mut deferral = edit(deferral);
        if !deferral.strips.is_empty() || !deferral.strip_names.is_empty() {
            deferral.strips.clear();
            deferral.strips_failed = true;
        }
    });
}

pub(crate) fn strips_allowed() -> bool {
    DEFERRAL.with(|deferral| {
        let deferral = deferral.borrow();
        deferral.escapes_open && !deferral.strips_forbidden
    })
}

pub(crate) fn watch_strips(spans: &[Span]) {
    DEFERRAL.with(|deferral| edit(deferral).strips.extend_from_slice(spans));
}

pub(crate) fn note_runner_containers(spans: &[Span]) {
    DEFERRAL.with(|deferral| edit(deferral).containers.extend_from_slice(spans));
}

pub(crate) fn has_runner_containers() -> bool {
    DEFERRAL.with(|deferral| !deferral.borrow().containers.is_empty())
}

pub(crate) fn is_runner_container(span: Span) -> bool {
    DEFERRAL.with(|deferral| deferral.borrow().containers.contains(&span))
}

pub(crate) fn containers_reprinted() -> bool {
    DEFERRAL.with(|deferral| deferral.borrow().containers_reprinted)
}

pub fn strips_failed() -> bool {
    DEFERRAL.with(|deferral| {
        let deferral = deferral.borrow();
        deferral.strips_failed || !deferral.strips.is_empty() || !deferral.strip_names.is_empty()
    })
}

pub struct StripsForbidden(bool);

impl StripsForbidden {
    pub fn enter() -> Self {
        Self(
            DEFERRAL.with(|deferral| std::mem::replace(&mut edit(deferral).strips_forbidden, true)),
        )
    }
}

impl Drop for StripsForbidden {
    fn drop(&mut self) {
        DEFERRAL.with(|deferral| edit(deferral).strips_forbidden = self.0);
    }
}

pub fn round_opened() {
    use_markers::round_opened();
    DEFERRAL.with(|deferral| {
        let mut deferral = edit(deferral);
        deferral.escape_names_opened = deferral.escape_names.clone();
        deferral.strip_names_opened = deferral.strip_names.clone();
        deferral.containers_reprinted_opened = deferral.containers_reprinted;
        deferral.containers_reprinted |= !deferral.containers.is_empty();
    });
}

pub fn round_discarded() {
    use_markers::round_discarded();
    DEFERRAL.with(|deferral| {
        let mut deferral = edit(deferral);
        deferral.escape_names = std::mem::take(&mut deferral.escape_names_opened);
        deferral.strip_names = std::mem::take(&mut deferral.strip_names_opened);
        deferral.containers_reprinted = deferral.containers_reprinted_opened;
    });
}

pub struct NameCarry(bool);

impl NameCarry {
    pub fn enter(on: bool) -> Self {
        Self(DEFERRAL.with(|deferral| std::mem::replace(&mut edit(deferral).carries_names, on)))
    }
}

impl Drop for NameCarry {
    fn drop(&mut self) {
        DEFERRAL.with(|deferral| edit(deferral).carries_names = self.0);
    }
}

pub(crate) fn defers() -> bool {
    DEFERRAL.with(|deferral| deferral.borrow().open)
}

pub(crate) fn defer(name: String) {
    if deferred_legacy_reach_trusted() {
        return;
    }
    DEFERRAL.with(|deferral| edit(deferral).pending.push(name));
}

pub(crate) fn defer_layered(token: String, layered: Layered) {
    defer(token.clone());
    DEFERRAL.with(|deferral| edit(deferral).layered.push((token, layered)));
}

pub(crate) fn defer_names(token: String, names: Vec<String>) {
    let held = DEFERRAL.with(|deferral| {
        deferral
            .borrow()
            .layered
            .iter()
            .any(|(pending, _)| *pending == token)
    });
    if held {
        return;
    }
    let layered = Layered {
        names,
        ..Layered::default()
    };
    defer_layered(token, layered);
}

fn widen_newest(token: &str, widen: impl FnOnce(&mut Layered)) {
    DEFERRAL.with(|deferral| {
        let mut deferral = edit(deferral);
        if let Some((_, layered)) = deferral
            .layered
            .iter_mut()
            .rev()
            .find(|(pending, _)| pending == token)
        {
            widen(layered);
        }
    });
}

fn merge<T: PartialEq + Clone>(held: &mut Option<Vec<T>>, more: &[T]) {
    let held = held.get_or_insert_with(Vec::new);
    for item in more {
        if !held.contains(item) {
            held.push(item.clone());
        }
    }
}

pub(crate) fn widen_layered(token: &str, used: Vec<String>, points_to: bool) {
    widen_newest(token, |layered| {
        match layered.used.is_some() {
            true => layered.both_sites |= layered.points_to != points_to,
            false => layered.points_to = points_to,
        }
        merge(&mut layered.used, &used);
    });
}

pub(crate) fn drop_layered(token: &str) {
    DEFERRAL.with(|deferral| {
        let mut deferral = edit(deferral);
        if let Some(last) = deferral
            .pending
            .iter()
            .rposition(|pending| pending == token)
        {
            deferral.pending.remove(last);
        }
        if let Some(last) = deferral
            .layered
            .iter()
            .rposition(|(pending, _)| pending == token)
        {
            deferral.layered.remove(last);
        }
    });
}

pub(crate) fn widen_late(token: &str, reads: &[untwist_eval::object::ProtoRead]) {
    widen_newest(token, |layered| merge(&mut layered.late_reads, reads));
}

pub(crate) fn widen_root(token: &str, root: &str) {
    widen_newest(token, |layered| {
        if !layered.roots.iter().any(|held| held == root) {
            layered.roots.push(root.to_string());
        }
    });
}

pub(crate) fn waive_observation(names: &[&str]) -> bool {
    DEFERRAL.with(|deferral| {
        let mut deferral = edit(deferral);
        let pending = |name: &&str| {
            deferral
                .layered
                .iter()
                .any(|(_, layered)| layered.names.iter().any(|held| held == name))
        };
        if !deferral.open || names.is_empty() || !names.iter().all(pending) {
            return false;
        }
        let names: Vec<String> = names.iter().map(|name| (*name).to_string()).collect();
        if !deferral.observations.contains(&names) {
            deferral.observations.push(names);
        }
        true
    })
}

pub(crate) fn observe_at_stage_end(names: &[&str]) -> bool {
    DEFERRAL.with(|deferral| {
        let mut deferral = edit(deferral);
        if !deferral.open || names.is_empty() {
            return false;
        }
        let names: Vec<String> = names.iter().map(|name| (*name).to_string()).collect();
        if !deferral.observations.contains(&names) {
            deferral.observations.push(names);
        }
        true
    })
}

pub fn settle_observations(mut observed: impl FnMut(&[&str]) -> bool) {
    let observations = DEFERRAL.with(|deferral| std::mem::take(&mut edit(deferral).observations));
    let failed = observations.iter().any(|names| {
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        observed(&names)
    });
    if failed {
        DEFERRAL.with(|deferral| {
            let mut deferral = edit(deferral);
            deferral.unverified = true;
            deferral.reached = true;
        });
    }
}

pub(crate) fn settle_layered(mut holds: impl FnMut(&Layered) -> bool) {
    let layered = DEFERRAL.with(|deferral| std::mem::take(&mut edit(deferral).layered));
    for (token, obligation) in layered {
        if obligation.postponed {
            verify_one(&token);
            DEFERRAL.with(|deferral| deferral.borrow_mut().postponed.push(obligation));
        } else if holds(&obligation) {
            verify_one(&token);
        } else {
            DEFERRAL.with(|deferral| edit(deferral).reached = true);
        }
    }
}

pub(crate) fn settle_postponed(mut holds: impl FnMut(&Layered) -> bool) {
    let postponed = DEFERRAL.with(|deferral| std::mem::take(&mut deferral.borrow_mut().postponed));
    if !postponed.iter().all(&mut holds) {
        DEFERRAL.with(|deferral| {
            let mut deferral = deferral.borrow_mut();
            deferral.unverified = true;
            deferral.reached = true;
        });
    }
}

pub(crate) fn verify(name: &str) {
    DEFERRAL.with(|deferral| edit(deferral).pending.retain(|pending| pending != name));
}

fn verify_one(name: &str) {
    DEFERRAL.with(|deferral| {
        let mut deferral = edit(deferral);
        if let Some(last) = deferral.pending.iter().rposition(|pending| pending == name) {
            deferral.pending.remove(last);
        }
    });
}

pub fn unverified() -> bool {
    DEFERRAL.with(|deferral| {
        let deferral = deferral.borrow();
        deferral.unverified
            || !deferral.postponed.is_empty()
            || !deferral.observations.is_empty()
            || !deferral.escape_names.is_empty()
    })
}

pub fn reach_failed() -> bool {
    DEFERRAL.with(|deferral| deferral.borrow().reached)
}

pub(crate) fn forget() {
    DEFERRAL.with(|deferral| {
        let mut deferral = edit(deferral);
        deferral.unverified = false;
        deferral.reached = false;
        deferral.pending.clear();
        deferral.layered.clear();
        deferral.postponed.clear();
        deferral.observations.clear();
        deferral.escapes.clear();
        deferral.escape_names.clear();
        deferral.escape_names_opened.clear();
        deferral.strips.clear();
        deferral.strip_names.clear();
        deferral.strip_names_opened.clear();
        deferral.strips_failed = false;
        deferral.containers.clear();
        deferral.containers_reprinted = false;
        deferral.containers_reprinted_opened = false;
        deferral.lazy_aliases.clear();
        deferral.guessed_last = false;
        deferral.keyed_guesses.clear();
        deferral.refuted_keyed = false;
        deferral.machinery_left = false;
    });
}

pub struct Forbidden(bool);

impl Forbidden {
    pub fn enter() -> Self {
        Self(DEFERRAL.with(|deferral| std::mem::replace(&mut edit(deferral).forbidden, true)))
    }
}

impl Drop for Forbidden {
    fn drop(&mut self) {
        DEFERRAL.with(|deferral| edit(deferral).forbidden = self.0);
    }
}

pub struct Rerunnable(bool);

impl Rerunnable {
    pub fn enter() -> Self {
        Self(DEFERRAL.with(|deferral| std::mem::replace(&mut edit(deferral).rerunnable, true)))
    }
}

impl Drop for Rerunnable {
    fn drop(&mut self) {
        DEFERRAL.with(|deferral| edit(deferral).rerunnable = self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn held(name: &str) -> Layered {
        Layered {
            names: vec![name.to_string()],
            ..Layered::default()
        }
    }

    fn counts() -> (usize, usize) {
        DEFERRAL.with(|deferral| {
            let deferral = deferral.borrow();
            (deferral.pending.len(), deferral.layered.len())
        })
    }

    #[test]
    fn dropping_a_later_speculation_keeps_the_obligation_an_earlier_round_kept() {
        forget();
        defer_layered("layered:a".to_string(), held("a"));
        defer_layered("layered:a".to_string(), held("a"));
        drop_layered("layered:a");
        let kept = counts();
        drop_layered("layered:a");
        let dropped = counts();
        forget();
        assert_eq!(kept, (1, 1));
        assert_eq!(dropped, (0, 0));
    }

    fn pending() -> usize {
        DEFERRAL.with(|deferral| deferral.borrow().pending.len())
    }

    fn widened() -> Vec<Layered> {
        DEFERRAL.with(|deferral| {
            deferral
                .borrow()
                .layered
                .iter()
                .map(|(_, layered)| layered.clone())
                .collect()
        })
    }

    #[test]
    fn widening_a_later_speculation_leaves_the_earlier_obligation_as_it_was() {
        forget();
        defer_layered("layered:a".to_string(), held("a"));
        widen_layered("layered:a", vec!["x".to_string()], false);
        defer_layered("layered:a".to_string(), held("a"));
        widen_layered("layered:a", vec!["y".to_string()], true);
        widen_root("layered:a", "Object");
        let entries = widened();
        forget();
        assert_eq!(entries[0].used, Some(vec!["x".to_string()]));
        assert!(!entries[0].points_to && entries[0].roots.is_empty());
        assert_eq!(entries[1].used, Some(vec!["y".to_string()]));
        assert!(entries[1].points_to);
    }

    #[test]
    fn widening_one_obligation_twice_keeps_both_checks() {
        forget();
        defer_layered("layered:a".to_string(), held("a"));
        widen_layered("layered:a", vec!["x".to_string()], false);
        widen_layered("layered:a", vec!["y".to_string()], true);
        let entries = widened();
        forget();
        assert_eq!(
            entries[0].used,
            Some(vec!["x".to_string(), "y".to_string()])
        );
        assert!(entries[0].both_sites);
    }

    #[test]
    fn one_holding_obligation_verifies_only_its_own_pending_entry() {
        forget();
        defer_layered("layered:a".to_string(), held("a"));
        defer_layered("layered:a".to_string(), held("b"));
        settle_layered(|layered| layered.names == ["a"]);
        let left = pending();
        forget();
        assert_eq!(left, 1);
    }
}
