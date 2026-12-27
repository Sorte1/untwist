use oxc_span::Span;

use crate::decode::DecoderProgram;

use super::super::collect::{Collected, FinalKey, MemberAccess, Stored, Trigger, TriggerKind};
use super::super::{span_contains, span_text};

const SPECIAL_NAMES: [&str; 20] = [
    "name",
    "length",
    "prototype",
    "caller",
    "arguments",
    "callee",
    "constructor",
    "apply",
    "bind",
    "call",
    "toString",
    "toLocaleString",
    "valueOf",
    "hasOwnProperty",
    "isPrototypeOf",
    "propertyIsEnumerable",
    "__defineGetter__",
    "__defineSetter__",
    "__lookupGetter__",
    "__lookupSetter__",
];
const PROTOTYPE_LINK: &str = "__proto__";

pub(super) struct Write<'a> {
    pub(super) key: &'a str,
    pub(super) span: Span,
    pub(super) container: Span,
    pub(super) stored: Stored,
}

pub(super) struct Entry<'a> {
    pub(super) memo: &'a str,
    pub(super) key: Span,
    pub(super) key_text: &'a str,
    pub(super) container: Span,
    pub(super) at: u32,
    pub(super) is_write: bool,
}

pub(super) struct Facts<'c, 'a> {
    pub(super) writes: Vec<Write<'a>>,
    pub(super) reads: Vec<(&'a str, Span)>,
    pub(super) entries: Vec<Entry<'a>>,
    collected: &'c Collected<'a>,
}

fn is_plain_name(name: &str) -> bool {
    name != PROTOTYPE_LINK && !SPECIAL_NAMES.contains(&name)
}

fn is_quiet(collected: &Collected<'_>, name: &str, array: &str) -> bool {
    collected.triggers.iter().all(|trigger| {
        matches!(
            trigger.kind,
            TriggerKind::Member(_) | TriggerKind::Monitored
        )
    }) && collected.arguments_stores.is_empty()
        && collected.captures.is_empty()
        && collected.rewrite.is_none()
        && collected.bare_uses.is_empty()
        && collected.calls.iter().all(|callee| *callee == array)
        && collected
            .gates
            .iter()
            .all(|gate| gate.root == name && gate.segment.is_none())
}

fn stored_at(collected: &Collected<'_>, span: Span) -> Stored {
    let mut found = collected
        .function_writes
        .iter()
        .filter(|write| write.span == span);
    match (found.next(), found.next()) {
        (Some(write), None) => write.stored,
        _ => Stored::Other,
    }
}

impl<'c, 'a> Facts<'c, 'a> {
    pub(super) fn of(
        program: &DecoderProgram<'a>,
        name: &'a str,
        collected: &'c Collected<'a>,
    ) -> Option<Self> {
        if !is_quiet(collected, name, program.string_array.name) {
            return None;
        }
        let mut facts = Self {
            writes: Vec::new(),
            reads: Vec::new(),
            entries: Vec::new(),
            collected,
        };
        for trigger in &collected.triggers {
            facts.note_write(trigger, name)?;
        }
        for access in &collected.accesses {
            if !access.local && access.peel.root == name {
                facts.note_access(access, program.source_text)?;
            }
        }
        Some(facts)
    }

    fn note_write(&mut self, trigger: &Trigger<'a>, name: &str) -> Option<()> {
        let TriggerKind::Member(peel) = &trigger.kind else {
            return Some(());
        };
        if peel.root != name {
            return None;
        }
        if let (None, FinalKey::Static(key)) = (peel.segment, peel.final_key) {
            self.writes.push(Write {
                key,
                span: trigger.span,
                container: peel.container_span,
                stored: stored_at(self.collected, trigger.span),
            });
        }
        Some(())
    }

    fn note_access(&mut self, access: &MemberAccess<'a>, source_text: &'a str) -> Option<()> {
        let peel = &access.peel;
        match (peel.segment, peel.final_key) {
            (None, FinalKey::Static(key)) if is_plain_name(key) => {
                if !access.is_write && !self.is_base_of_an_entry(peel.container_span) {
                    self.reads.push((key, peel.container_span));
                }
            }
            (Some(memo), FinalKey::Computed(key)) if is_plain_name(memo) => {
                self.entries.push(Entry {
                    memo,
                    key,
                    key_text: span_text(key, source_text),
                    container: peel.container_span,
                    at: access.at,
                    is_write: access.is_write,
                });
            }
            _ => return None,
        }
        Some(())
    }

    fn is_base_of_an_entry(&self, root: Span) -> bool {
        self.collected.accesses.iter().any(|access| {
            access.peel.segment.is_some() && access.peel.container_span.start == root.start
        })
    }

    pub(super) fn writes_in(&self, region: Span) -> impl Iterator<Item = &Write<'a>> {
        self.writes
            .iter()
            .filter(move |write| span_contains(region, write.span))
    }
}
