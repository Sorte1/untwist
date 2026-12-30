use oxc_allocator::Allocator;
use oxc_syntax::symbol::SymbolFlags;
use std::collections::{HashMap, HashSet};
use untwist_core::ast_util::key_names::{key_names, text_names};
use untwist_core::ast_util::naming_slot::reads_names;
use untwist_core::depth::{limits_for, scan};
use untwist_core::parse::{has_error, parse_program};
use untwist_core::semantic::{assume_shared_globals, build_scoping, SharedGlobals};
use untwist_deobfuscate::calls::agnostic::{
    names_reached_from, opens_builtin_chains, NamesReached,
};
use untwist_eval::stack;

use super::global_keys::reads_unknown_globals;
use super::global_writes::{global_writes, GlobalWrites, EVERY_ROOT};
use untwist_core::semantic::builtins::{self, Builtins, WindowFlow};

struct Seen {
    script: bool,
    bound: HashSet<String>,
    lexical: HashSet<String>,
    free: HashSet<String>,
    written: HashSet<String>,
    global_written: GlobalWrites,
    replaces_any_global: bool,
    keys: HashSet<String>,
    readable: bool,
    names_read: bool,
    reads_unknown_globals: bool,
    builtins: Builtins,
    reaches_builtins: bool,
    window: WindowFlow,
    joined: Halves,
}

#[derive(Clone, Copy, Default)]
struct Halves {
    escapes: bool,
    written: bool,
}

impl Seen {
    fn names(&self, name: &str) -> bool {
        self.free.contains(name) || (self.script && self.bound.contains(name))
    }

    fn reaches(&self, name: &str) -> bool {
        self.names(name) || self.global_written.names.contains(name) || self.keys.contains(name)
    }

    fn named(&self) -> impl Iterator<Item = &str> {
        let bound = self.bound.iter().filter(|_| self.script);
        self.free
            .iter()
            .chain(bound)
            .chain(self.global_written.names.iter())
            .chain(self.keys.iter())
            .map(String::as_str)
    }
}

fn fits_this_stack(source: &str) -> bool {
    scan(source, &limits_for(stack::room(), source.len())).is_ok()
}

fn unreadable() -> Seen {
    Seen {
        script: true,
        bound: HashSet::new(),
        lexical: HashSet::new(),
        free: HashSet::new(),
        written: HashSet::new(),
        global_written: GlobalWrites::default(),
        replaces_any_global: true,
        keys: HashSet::new(),
        readable: false,
        names_read: true,
        reads_unknown_globals: true,
        builtins: Builtins::Unknown,
        reaches_builtins: true,
        window: WindowFlow {
            escapes: true,
            written: true,
            ..WindowFlow::default()
        },
        joined: Halves::default(),
    }
}

fn seen(source: &str, commonjs: bool, unsafe_transforms: bool) -> Seen {
    if !fits_this_stack(source) {
        return unreadable();
    }
    let alloc = Allocator::default();
    let parsed = parse_program(&alloc, source);
    let scoping = build_scoping(&parsed.program).scoping;
    let module = parsed.program.source_type.is_module();
    let (builtins, window) = {
        let beside_scripts = SharedGlobals {
            other_scripts: true,
            ..SharedGlobals::default()
        };
        let _shared = assume_shared_globals((!commonjs).then_some(beside_scripts));
        builtins::scan_beside_scripts(&parsed.program, &scoping, module, &EVERY_ROOT)
    };
    let written = global_writes(&parsed.program);
    let opens_chains = opens_builtin_chains(&parsed.program, &scoping);
    Seen {
        script: !commonjs && !parsed.program.source_type.is_module(),
        bound: scoping
            .get_bindings(scoping.root_scope_id())
            .keys()
            .map(|name| name.as_str().to_string())
            .collect(),
        lexical: scoping
            .get_bindings(scoping.root_scope_id())
            .iter()
            .filter(|(_, symbol)| {
                scoping
                    .symbol_flags(**symbol)
                    .intersects(SymbolFlags::BlockScoped)
            })
            .map(|(name, _)| name.as_str().to_string())
            .collect(),
        free: scoping
            .root_unresolved_references()
            .keys()
            .map(|name| name.as_str().to_string())
            .collect(),
        written: scoping
            .root_unresolved_references()
            .iter()
            .filter(|(_, ids)| ids.iter().any(|id| scoping.get_reference(*id).is_write()))
            .map(|(name, _)| name.as_str().to_string())
            .collect(),
        replaces_any_global: written.every,
        global_written: {
            let mut written = written;
            written.every |= !builtins.allows_safe(unsafe_transforms);
            written.every |= !unsafe_transforms && opens_chains;
            written
        },
        keys: key_names(&parsed.program, &scoping)
            .into_iter()
            .chain(text_names(&parsed.program, &scoping))
            .collect(),
        readable: !has_error(&parsed.diagnostics),
        names_read: reads_names(&parsed.program, &scoping),
        reads_unknown_globals: reads_unknown_globals(&parsed.program, &scoping),
        builtins,
        reaches_builtins: opens_chains || builtins != Builtins::Intact,
        window,
        joined: Halves::default(),
    }
}

fn another(all: &[Seen], own: usize, holds: impl Fn(&Seen) -> bool) -> bool {
    all.iter()
        .enumerate()
        .any(|(index, other)| index != own && (!other.readable || holds(other)))
}

fn reads_any_key(seen: &Seen) -> bool {
    seen.reads_unknown_globals || seen.window.reads_unknown_keys
}

fn is_read_by_name(all: &[Seen], own: usize, name: &str) -> bool {
    reads_any_key(&all[own])
        || all[own].keys.contains(name)
        || another(all, own, |other| {
            reads_any_key(other) || other.reaches(name)
        })
}

fn is_replaced(all: &[Seen], own: usize, name: &str) -> bool {
    all[own].replaces_any_global
        || all[own].global_written.names.contains(name)
        || all[own].keys.contains(name)
        || another(all, own, |other| {
            other.replaces_any_global || other.window.written || other.reaches(name)
        })
}

fn joined_halves(all: &[Seen], own: usize) -> Halves {
    let flow = &all[own].window;
    let read = |name: &String| is_read_by_name(all, own, name);
    let replaced = |name: &String| is_replaced(all, own, name);
    Halves {
        escapes: flow.escapes || flow.kept.iter().any(read),
        written: flow.written || flow.stores.iter().any(replaced),
    }
}

fn with_joined_halves(all: Vec<Seen>) -> Vec<Seen> {
    let halves: Vec<Halves> = (0..all.len()).map(|own| joined_halves(&all, own)).collect();
    all.into_iter()
        .zip(halves)
        .map(|(seen, joined)| Seen { joined, ..seen })
        .collect()
}

fn unseen_halves(all: &[Seen], own: usize) -> Halves {
    let any = |holds: fn(&Halves) -> bool| {
        all.iter()
            .enumerate()
            .any(|(index, seen)| index != own && holds(&seen.joined))
    };
    let Seen { window, joined, .. } = &all[own];
    Halves {
        escapes: any(|halves| halves.escapes) || (joined.escapes && !window.escapes),
        written: any(|halves| halves.written) || (joined.written && !window.written),
    }
}

fn window_met_outside(all: &[Seen], own: usize) -> Option<usize> {
    let window = &all[own].window;
    let unseen = unseen_halves(all, own);
    let meet = (window.escapes || unseen.escapes) && (window.written || unseen.written);
    if !meet || (window.escapes && window.written) {
        return None;
    }
    let others = || all.iter().enumerate().filter(|(index, _)| *index != own);
    others()
        .find(|(_, seen)| seen.joined.escapes || seen.joined.written)
        .or_else(|| others().next())
        .map(|(index, _)| index)
}

fn reaches_others(source: &str, others: &[&str], foreign: SharedGlobals) -> NamesReached {
    let alloc = Allocator::default();
    let parsed = parse_program(&alloc, source);
    let scoping = build_scoping(&parsed.program).scoping;
    let _foreign = assume_shared_globals(Some(foreign));
    names_reached_from(&parsed.program, &scoping, others)
}

fn other_script_names(all: &[Seen], own: usize) -> Vec<&str> {
    let mut names: Vec<&str> = all
        .iter()
        .enumerate()
        .filter(|(index, other)| *index != own && other.script)
        .flat_map(|(_, other)| other.bound.iter().chain(other.global_written.names.iter()))
        .map(String::as_str)
        .filter(|name| !all[own].script || !all[own].bound.contains(*name))
        .collect();
    names.sort_unstable();
    names.dedup();
    names
}

#[derive(Default)]
pub(super) struct Shared {
    pub globals: Vec<Option<SharedGlobals>>,
    pub causes: Vec<Option<String>>,
}

pub(super) fn shared_globals(
    sources: &[&str],
    commonjs: &[bool],
    unsafe_transforms: bool,
) -> Shared {
    if sources.len() < 2 {
        return Shared {
            globals: vec![None; sources.len()],
            causes: vec![None; sources.len()],
        };
    }
    let all: Vec<Seen> = sources
        .iter()
        .enumerate()
        .map(|(index, source)| {
            let commonjs = commonjs.get(index).copied().unwrap_or(false);
            seen(source, commonjs, unsafe_transforms)
        })
        .collect();
    let all = with_joined_halves(all);
    let reached: Vec<NamesReached> = sources
        .iter()
        .enumerate()
        .map(
            |(index, source)| match all[index].readable && !others_unknown(&all, index) {
                true => {
                    let foreign = SharedGlobals {
                        names: rebound_elsewhere(&all, index, unsafe_transforms)
                            .into_iter()
                            .collect(),
                        ..foreign_of(&all, index, unsafe_transforms)
                    };
                    reaches_others(source, &other_script_names(&all, index), foreign)
                }
                false => NamesReached {
                    reached: true,
                    observed: true,
                    at: None,
                },
            },
        )
        .collect();
    let globals: Vec<Option<SharedGlobals>> = (0..all.len())
        .map(|index| Some(shared_for(&all, &reached, index, unsafe_transforms)))
        .collect();
    let causes = globals
        .iter()
        .enumerate()
        .map(|(index, shared)| {
            let every_name = shared.as_ref().is_some_and(|shared| shared.every_name);
            every_name
                .then(|| cause_of(sources, (&all, &reached), index, unsafe_transforms))
                .flatten()
        })
        .collect();
    Shared { globals, causes }
}

fn line_of(source: &str, at: u32) -> usize {
    let end = source.len().min(at as usize);
    source.as_bytes()[..end]
        .iter()
        .filter(|byte| **byte == b'\n')
        .count()
        + 1
}

fn cause_of(
    sources: &[&str],
    (all, reached): (&[Seen], &[NamesReached]),
    own: usize,
    unsafe_transforms: bool,
) -> Option<String> {
    if !all[own].readable {
        return None;
    }
    if builtins_unclean(all, unsafe_transforms) {
        let (index, seen) = all
            .iter()
            .enumerate()
            .find(|(_, seen)| seen.builtins != Builtins::Intact)?;
        return Some(format!(
            "input {}, {}",
            index + 1,
            builtins_cause(seen.builtins)
        ));
    }
    if let Some(index) = window_met_outside(all, own).filter(|_| !unsafe_transforms) {
        return Some(format!(
            "input {}, {}",
            index + 1,
            builtins_cause(Builtins::Aliased)
        ));
    }
    let (index, found) = reached
        .iter()
        .enumerate()
        .filter(|(index, _)| *index != own)
        .find(|(_, found)| found.reached || (!unsafe_transforms && found.observed))?;
    Some(match found.at {
        Some(span) => format!(
            "input {}, line {}",
            index + 1,
            line_of(sources[index], span.start)
        ),
        None => format!("input {}, which could not be read in full", index + 1),
    })
}

fn builtins_cause(verdict: Builtins) -> &'static str {
    match verdict {
        Builtins::Written => "which may write a built-in or one of its prototypes",
        Builtins::Aliased => {
            "which may hand on a built-in, one of its prototypes, the global object or a callback"
        }
        Builtins::Unknown | Builtins::Intact => {
            "whose use of built-ins could not be judged in full"
        }
    }
}

fn shared_for(
    all: &[Seen],
    reached: &[NamesReached],
    own: usize,
    unsafe_transforms: bool,
) -> SharedGlobals {
    let others = || {
        all.iter()
            .enumerate()
            .filter(move |(index, _)| *index != own)
    };
    let observed_elsewhere = others().any(|(index, _)| reached[index].observed);
    let every_name = !all[own].readable
        || builtins_unclean(all, unsafe_transforms)
        || (!unsafe_transforms && window_met_outside(all, own).is_some())
        || others().any(|(index, _)| reached[index].reached)
        || (!unsafe_transforms && observed_elsewhere);
    let names = all[own]
        .bound
        .iter()
        .chain(all[own].global_written.names.iter())
        .filter(|name| others().any(|(_, other)| other.names(name)))
        .cloned()
        .collect();
    let SharedGlobals {
        every_foreign,
        foreign,
        every_foreign_input,
        foreign_inputs,
        ..
    } = foreign_of(all, own, unsafe_transforms);
    let other_scripts = others().any(|(_, other)| other.script);
    let named_elsewhere = others()
        .flat_map(|(_, other)| other.named())
        .map(str::to_string)
        .collect();
    let unseen = match unsafe_transforms {
        true => Halves::default(),
        false => unseen_halves(all, own),
    };
    let names_read_elsewhere = others().any(|(_, other)| other.names_read);
    let every_lexical_elsewhere = others().any(|(_, other)| !other.readable);
    let lexical_elsewhere = others()
        .filter(|(_, other)| other.script)
        .flat_map(|(_, other)| other.lexical.iter().cloned())
        .collect();
    SharedGlobals {
        every_lexical_elsewhere,
        lexical_elsewhere,
        window_escapes_elsewhere: unseen.escapes,
        window_written_elsewhere: unseen.written,
        builtins_reached_elsewhere: others().any(|(_, other)| other.reaches_builtins),
        names_read_elsewhere,
        every_name,
        names,
        every_foreign,
        foreign,
        every_foreign_input,
        foreign_inputs,
        other_scripts,
        observed_elsewhere,
        named_elsewhere,
        named_inputs: named_inputs(all, own).into_iter().collect(),
        keyed_elsewhere: others()
            .flat_map(|(_, other)| other.keys.iter().cloned())
            .collect(),
        unknown_globals_input: others()
            .find(|(_, other)| !unsafe_transforms && other.reads_unknown_globals)
            .map(|(index, _)| index + 1),
    }
}

fn named_inputs(all: &[Seen], own: usize) -> HashMap<String, usize> {
    let mut named = HashMap::new();
    for (index, other) in all.iter().enumerate().filter(|(index, _)| *index != own) {
        for name in other.named() {
            named.entry(name.to_string()).or_insert(index + 1);
        }
    }
    named
}

fn rebound_elsewhere(all: &[Seen], own: usize, unsafe_transforms: bool) -> Vec<String> {
    if unsafe_transforms || !all[own].script {
        return Vec::new();
    }
    let named: HashSet<&str> = all
        .iter()
        .enumerate()
        .filter(|(index, _)| *index != own)
        .flat_map(|(_, other)| other.named())
        .collect();
    all[own]
        .bound
        .iter()
        .filter(|name| named.contains(name.as_str()))
        .cloned()
        .collect()
}

fn builtins_unclean(all: &[Seen], unsafe_transforms: bool) -> bool {
    !unsafe_transforms && all.iter().any(|seen| seen.builtins != Builtins::Intact)
}

fn others_unknown(all: &[Seen], own: usize) -> bool {
    all.iter()
        .enumerate()
        .any(|(index, other)| index != own && !other.readable)
}

fn note_foreign(shared: &mut SharedGlobals, name: &str, input: usize) {
    shared.foreign.insert(name.to_string());
    shared
        .foreign_inputs
        .entry(name.to_string())
        .or_insert(input);
}

fn names_written_through_a_window(all: &[Seen], own: usize) -> Vec<(&str, usize)> {
    let escapes = |index: usize| all[index].joined.escapes;
    let mut others = (0..all.len()).filter(|index| *index != own);
    let elsewhere = match unseen_halves(all, own).escapes {
        true => others
            .clone()
            .find(|index| escapes(*index))
            .or(others.next()),
        false => None,
    };
    all.iter()
        .enumerate()
        .filter_map(|(index, seen)| match index == own {
            true => Some((seen, elsewhere? + 1)),
            false => (escapes(own) || elsewhere.is_some()).then_some((seen, index + 1)),
        })
        .flat_map(|(seen, input)| {
            let names = seen.window.written_names.iter();
            names.map(move |name| (name.as_str(), input))
        })
        .collect()
}

fn foreign_of(all: &[Seen], own: usize, unsafe_transforms: bool) -> SharedGlobals {
    let others = all.iter().enumerate().filter(|(index, _)| *index != own);
    let mut shared = SharedGlobals::default();
    for (index, other) in others {
        if !other.readable || other.global_written.every {
            shared.every_foreign = true;
            shared.every_foreign_input.get_or_insert(index + 1);
        }
        let bound = other.bound.iter().filter(|_| other.script);
        for name in bound
            .chain(other.written.iter())
            .chain(other.global_written.names.iter())
        {
            note_foreign(&mut shared, name, index + 1);
        }
    }
    if !unsafe_transforms {
        for (name, input) in names_written_through_a_window(all, own) {
            note_foreign(&mut shared, name, input);
        }
        for (index, seen) in all.iter().enumerate() {
            for name in &seen.window.defined_names {
                note_foreign(&mut shared, name, index + 1);
            }
        }
    }
    if let Some(index) = window_met_outside(all, own).filter(|_| !unsafe_transforms) {
        shared.every_foreign = true;
        shared.every_foreign_input.get_or_insert(index + 1);
    }
    shared
}

pub(super) fn names_read_in_any(programs: &[oxc_ast::ast::Program<'_>]) -> Option<SharedGlobals> {
    if programs.len() < 2 {
        return None;
    }
    let read = programs
        .iter()
        .any(|program| reads_names(program, &build_scoping(program).scoping));
    read.then(|| SharedGlobals {
        names_read_elsewhere: true,
        ..SharedGlobals::default()
    })
}
