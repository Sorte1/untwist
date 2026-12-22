use std::cell::RefCell;
use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Weak};

use oxc_ast::ast::Program;
use oxc_semantic::Scoping;
use oxc_span::Span;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHasher};
use untwist_core::pass::memo;

use super::audit;
use super::shape::{shape_program, Shaped};
use super::table::Table;
use super::LibraryNames;

#[derive(Clone, Copy, PartialEq, Eq)]
struct Key {
    tokens: u32,
    shape: u64,
    units: u64,
    bindings: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Quiet(memo::Key);

struct Entry {
    table: Weak<Table>,
    key: Key,
    declared: Vec<(SymbolId, Span)>,
    found: Arc<LibraryNames>,
    quiet: Option<Quiet>,
}

thread_local! {
    static LAST: RefCell<Option<Entry>> = const { RefCell::new(None) };
}

static COMPUTED: AtomicUsize = AtomicUsize::new(0);

pub fn computed() -> usize {
    COMPUTED.load(Ordering::Relaxed)
}

pub fn forget_last_match() {
    LAST.with(|last| last.borrow_mut().take());
}

pub fn quiet(program: &Program<'_>) -> Option<Quiet> {
    memo::current(program).map(Quiet)
}

fn quiet_after_traversal(program: &Program<'_>) -> Option<Quiet> {
    memo::after_traversal(program).map(Quiet)
}

pub fn renamed(before: Option<Quiet>, program: &Program<'_>, renames: usize, keeps_shapes: bool) {
    let Some(before) = before.filter(|_| renames > 0) else {
        return;
    };
    LAST.with(|last| {
        let mut last = last.borrow_mut();
        let Some(entry) = last.as_mut().filter(|entry| entry.quiet == Some(before)) else {
            return;
        };
        entry.quiet = keeps_shapes
            .then(|| quiet_after_traversal(program))
            .flatten();
    });
}

fn key_of(shaped: &Shaped<'_, '_>, scoping: &Scoping) -> Key {
    let tokens = shaped.units.last().map_or(0, |program| program.len);
    let mut units = FxHasher::default();
    for unit in &shaped.units {
        (unit.span.start, unit.span.end, unit.start, unit.len).hash(&mut units);
        unit.binding
            .map(|symbol| {
                let span = scoping.symbol_span(symbol);
                (span.start, span.end)
            })
            .hash(&mut units);
    }
    Key {
        tokens,
        shape: shaped.prefix.range(0, tokens),
        units: units.finish(),
        bindings: shaped.bindings,
    }
}

fn symbols_of(found: &LibraryNames) -> Vec<SymbolId> {
    let mut symbols: Vec<SymbolId> = found
        .names
        .keys()
        .copied()
        .chain(found.conflicts.iter().map(|(symbol, _)| *symbol))
        .collect();
    symbols.sort_unstable();
    symbols.dedup();
    symbols
}

fn same_ids(declared: &[(SymbolId, Span)], scoping: &Scoping) -> bool {
    declared.iter().all(|(symbol, span)| {
        symbol.index() < scoping.symbols_len() && scoping.symbol_span(*symbol) == *span
    })
}

fn remapped(entry: &Entry, scoping: &Scoping) -> Option<LibraryNames> {
    let mut by_span: FxHashMap<Span, Option<SymbolId>> = FxHashMap::default();
    for symbol in scoping.symbol_ids() {
        by_span
            .entry(scoping.symbol_span(symbol))
            .and_modify(|known| *known = None)
            .or_insert(Some(symbol));
    }
    let mut moved: FxHashMap<SymbolId, SymbolId> = FxHashMap::default();
    for (old, span) in &entry.declared {
        moved.insert(*old, (*by_span.get(span)?)?);
    }
    let found = &entry.found;
    Some(LibraryNames {
        names: found
            .names
            .iter()
            .map(|(symbol, name)| (moved[symbol], name.clone()))
            .collect(),
        conflicts: found
            .conflicts
            .iter()
            .map(|(symbol, names)| (moved[symbol], names.clone()))
            .collect(),
        hits: found.hits.clone(),
    })
}

fn same_table(entry: &Entry, table: &Arc<Table>) -> bool {
    entry
        .table
        .upgrade()
        .is_some_and(|known| Arc::ptr_eq(&known, table))
}

fn found_for(entry: &Entry, scoping: &Scoping) -> Option<Arc<LibraryNames>> {
    if same_ids(&entry.declared, scoping) {
        return Some(Arc::clone(&entry.found));
    }
    remapped(entry, scoping).map(Arc::new)
}

fn reuse(
    entry: &Entry,
    table: &Arc<Table>,
    key: Key,
    scoping: &Scoping,
) -> Option<Arc<LibraryNames>> {
    if !same_table(entry, table) || entry.key != key {
        return None;
    }
    found_for(entry, scoping)
}

fn quietly(
    table: &Arc<Table>,
    program: &Program<'_>,
    scoping: &Scoping,
) -> Option<(Key, Arc<LibraryNames>)> {
    let now = quiet(program)?;
    LAST.with(|last| {
        let last = last.borrow();
        let entry = last
            .as_ref()
            .filter(|entry| entry.quiet == Some(now) && same_table(entry, table))?;
        Some((entry.key, found_for(entry, scoping)?))
    })
}

fn audited(
    table: &Table,
    program: &Program<'_>,
    scoping: &Scoping,
    (key, found): (Key, &LibraryNames),
    compute: impl FnOnce(&Table, &Shaped<'_, '_>, &Scoping) -> LibraryNames,
) {
    let shaped = shape_program(program, scoping);
    let fresh = compute(table, &shaped, scoping);
    audit::check(
        key_of(&shaped, scoping) == key,
        audit::same_names(&fresh, found),
    );
}

pub(super) fn matched(
    table: &Arc<Table>,
    program: &Program<'_>,
    scoping: &Scoping,
    compute: impl FnOnce(&Table, &Shaped<'_, '_>, &Scoping) -> LibraryNames,
) -> Arc<LibraryNames> {
    if table.is_empty() {
        return Arc::new(LibraryNames::default());
    }
    if let Some((key, found)) = quietly(table, program, scoping) {
        audit::quiet_hit();
        if audit::auditing() {
            audited(table, program, scoping, (key, &found), compute);
        }
        return found;
    }
    matched_with(|_| Arc::clone(table), program, scoping, compute)
}

fn matched_before(
    table: &Arc<Table>,
    key: Key,
    program: &Program<'_>,
    scoping: &Scoping,
) -> Option<Arc<LibraryNames>> {
    LAST.with(|last| {
        let mut last = last.borrow_mut();
        let entry = last.as_mut()?;
        let found = reuse(entry, table, key, scoping)?;
        entry.quiet = quiet(program);
        Some(found)
    })
}

pub(super) fn matched_with(
    table_for: impl FnOnce(&Shaped<'_, '_>) -> Arc<Table>,
    program: &Program<'_>,
    scoping: &Scoping,
    compute: impl FnOnce(&Table, &Shaped<'_, '_>, &Scoping) -> LibraryNames,
) -> Arc<LibraryNames> {
    let shaped = shape_program(program, scoping);
    let table = &table_for(&shaped);
    if table.is_empty() {
        return Arc::new(LibraryNames::default());
    }
    let key = key_of(&shaped, scoping);
    if let Some(found) = matched_before(table, key, program, scoping) {
        return found;
    }
    COMPUTED.fetch_add(1, Ordering::Relaxed);
    let found = Arc::new(compute(table, &shaped, scoping));
    let declared = symbols_of(&found)
        .into_iter()
        .map(|symbol| (symbol, scoping.symbol_span(symbol)))
        .collect();
    let entry = Entry {
        table: Arc::downgrade(table),
        key,
        declared,
        found: Arc::clone(&found),
        quiet: quiet(program),
    };
    LAST.with(|last| *last.borrow_mut() = Some(entry));
    found
}
