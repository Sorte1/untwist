use std::cell::{Cell, RefCell};

use oxc_ast::ast::Program;
use oxc_semantic::Scoping;
use rustc_hash::FxHashMap;

use super::super::group::{Before, Effects, PassStamp};
use super::super::{settled, PassGroup};
use super::audit::auditing;
#[cfg(not(target_arch = "wasm32"))]
use super::audit::{fingerprint, violation};

struct Entry {
    stamps: Vec<PassStamp>,
    effects: Effects,
}

struct Scope {
    id: u64,
    program: usize,
    entries: FxHashMap<Vec<&'static str>, Entry>,
    seen: Option<(u64, u64)>,
}

const NESTING: usize = 8;

thread_local! {
    static SCOPES: RefCell<[Option<Scope>; NESTING]> =
        const { RefCell::new([const { None }; NESTING]) };
    static NEXT: Cell<u64> = const { Cell::new(0) };
}

pub struct SkipScope {
    id: u64,
}

impl Drop for SkipScope {
    fn drop(&mut self) {
        SCOPES.with(|scopes| {
            for slot in scopes.borrow_mut().iter_mut() {
                if slot.as_ref().is_some_and(|scope| scope.id == self.id) {
                    *slot = None;
                }
            }
        });
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn seen_now(program: &Program<'_>) -> Option<(u64, u64)> {
    auditing().then(|| (settled::edits(), fingerprint(program)))
}

#[cfg(target_arch = "wasm32")]
fn seen_now(_program: &Program<'_>) -> Option<(u64, u64)> {
    None
}

fn address(program: &Program<'_>) -> usize {
    std::ptr::from_ref(program) as usize
}

pub fn open(program: &Program<'_>) -> SkipScope {
    let id = NEXT.with(|next| {
        let id = next.get();
        next.set(id + 1);
        id
    });
    let seen = seen_now(program);
    let scope = Scope {
        id,
        program: address(program),
        entries: FxHashMap::default(),
        seen,
    };
    SCOPES.with(|scopes| {
        let mut scopes = scopes.borrow_mut();
        let free = scopes
            .iter()
            .rposition(Option::is_some)
            .map_or(0, |last| last + 1);
        if let Some(slot) = scopes.get_mut(free) {
            *slot = Some(scope);
        }
    });
    SkipScope { id }
}

fn with_scope<R>(program: &Program<'_>, act: impl FnOnce(&mut Scope) -> R) -> Option<R> {
    let at = address(program);
    SCOPES.with(|scopes| {
        let mut scopes = scopes.borrow_mut();
        scopes
            .iter_mut()
            .rev()
            .flatten()
            .find(|scope| scope.program == at)
            .map(act)
    })
}

pub(crate) enum Plan {
    Skip(Effects),
    Run(Option<Pending>),
}

pub(crate) struct Pending {
    stamps: Option<Vec<PassStamp>>,
    expected: Option<Effects>,
    notes_from: usize,
    before: Before,
}

#[cfg(not(target_arch = "wasm32"))]
fn check_unseen_edit(scope: &Scope, program: &Program<'_>, group: &PassGroup<'_>) {
    let Some((edits, printed)) = scope.seen else {
        return;
    };
    if edits == settled::edits() && printed != fingerprint(program) {
        violation(format!(
            "skip audit: the program changed outside a pass group without settled::edited() (edit generation {edits}, before {})",
            group.pass_names().join(", ")
        ));
    }
}

fn matching(scope: &Scope, group: &PassGroup<'_>, stamps: &[PassStamp]) -> Option<Effects> {
    let entry = scope.entries.get(group.pass_names())?;
    group.replayable((&entry.stamps, &entry.effects), stamps)
}

pub(crate) fn plan(group: &PassGroup<'_>, program: &Program<'_>, scoping: &Scoping) -> Plan {
    let auditing = auditing();
    let planned = with_scope(program, |scope| {
        #[cfg(not(target_arch = "wasm32"))]
        if auditing {
            check_unseen_edit(scope, program, group);
        }
        let stamps = group.stamps(scoping);
        let expected = stamps
            .as_deref()
            .filter(|_| group.may_skip() && settled::replay_allowed() && super::skipping())
            .and_then(|stamps| matching(scope, group, stamps));
        if let (Some(effects), Some(stamps), false) = (&expected, &stamps, auditing) {
            let entry = Entry {
                stamps: stamps.clone(),
                effects: effects.clone(),
            };
            scope.entries.insert(group.pass_names().to_vec(), entry);
            return Plan::Skip(effects.clone());
        }
        Plan::Run(Some(Pending {
            stamps,
            expected,
            notes_from: group.notes_len(),
            before: group.before(),
        }))
    });
    planned.unwrap_or(Plan::Run(None))
}

#[cfg(not(target_arch = "wasm32"))]
fn audit(group: &PassGroup<'_>, expected: &Effects, actual: &Effects) {
    if group.total_changes() == 0 && expected == actual {
        return;
    }
    violation(format!(
        "skip audit: {} would have been skipped but its run differs: changes {:?}, expected {expected:#?}, got {actual:#?}",
        group.pass_names().join(", "),
        group.per_pass_changes()
    ));
}

pub(crate) fn settle(group: &PassGroup<'_>, program: &Program<'_>, pending: Option<Pending>) {
    let Some(pending) = pending else {
        return;
    };
    let watched = pending.stamps.is_some() || pending.expected.is_some();
    let actual = watched.then(|| group.effects(pending.notes_from, pending.before));
    #[cfg(not(target_arch = "wasm32"))]
    if let (Some(expected), Some(actual)) = (&pending.expected, &actual) {
        audit(group, expected, actual);
    }
    let noted = (group.total_changes() == 0 && !group.was_steered())
        .then_some(pending.stamps.zip(actual))
        .flatten();
    let seen = seen_now(program);
    if !watched && seen.is_none() {
        return;
    }
    with_scope(program, |scope| {
        if seen.is_some() {
            scope.seen = seen;
        }
        match noted {
            Some((stamps, effects)) => {
                let entry = Entry { stamps, effects };
                scope.entries.insert(group.pass_names().to_vec(), entry);
            }
            None if watched => {
                scope.entries.remove(group.pass_names());
            }
            None => {}
        }
    });
}
