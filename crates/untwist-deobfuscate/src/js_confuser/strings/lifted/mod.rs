mod collect;
mod shape;

use oxc_ast::ast::*;
use oxc_ast_visit::VisitJs;
use oxc_semantic::Scoping;
use oxc_span::Span;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};
use untwist_core::semantic::is_foreign_global;
use untwist_eval::fold::Const;

use super::super::base91;
use super::super::names::{names, Names};
use super::super::refs::{scan_expression, scan_function, Refs};
use super::super::templates::matches_get_global_at;
use super::super::tokens::FIXED;
use super::pairs::PairScan;
use super::sandbox::{js_string_literal, run, BYTE_SINK};
use collect::{top_values, FnFacts, LiftDef};
use shape::{bound_object, global_member, Satellite};

pub(in crate::js_confuser) use collect::{inert, rest_symbol};
pub(super) use collect::{rest_symbol as lifted_rest, Lift};

pub(super) struct Lifted {
    pub(super) folds: Vec<(Span, String)>,
    pub(super) dead: FxHashSet<SymbolId>,
    pub(super) statements: Vec<(SymbolId, Span)>,
    pub(super) bare: Vec<(Span, Vec<SymbolId>)>,
}

struct Prelude {
    sink: SymbolId,
    getter: SymbolId,
    object: SymbolId,
    decoder: SymbolId,
    bytes: SymbolId,
}

struct Pair {
    getter: SymbolId,
    decoder: SymbolId,
}

struct Env<'k, 'a, 's> {
    program: &'k Program<'a>,
    scoping: &'s Scoping,
    refs: &'s Refs<'a>,
    names: Names<'s>,
    lift: Lift,
    values: FxHashMap<SymbolId, &'k Expression<'a>>,
}

fn reads(scoping: &Scoping, symbol: SymbolId) -> usize {
    scoping
        .get_resolved_reference_ids(symbol)
        .iter()
        .filter(|id| !scoping.get_reference(**id).is_write())
        .count()
}

fn writes(scoping: &Scoping, symbol: SymbolId) -> usize {
    scoping
        .get_resolved_reference_ids(symbol)
        .iter()
        .filter(|id| scoping.get_reference(**id).is_write())
        .count()
}

impl<'k, 'a> Env<'k, 'a, '_> {
    fn def(&self, symbol: SymbolId) -> Option<&LiftDef> {
        let [only] = self.lift.defs.get(&symbol)?.as_slice() else {
            return None;
        };
        let once = writes(self.scoping, symbol) == usize::from(only.assigned)
            && self.refs.declared_once(symbol, self.scoping);
        once.then_some(only)
    }

    fn function(&self, symbol: SymbolId) -> Option<&FnFacts> {
        self.def(symbol)
            .filter(|def| def.early)
            .and_then(|def| def.function.as_ref())
    }

    fn other(&self, symbol: SymbolId) -> Option<&'k Expression<'a>> {
        self.def(symbol)
            .filter(|def| def.top.is_some() && def.function.is_none())?;
        self.values.get(&symbol).copied()
    }

    fn top_index(&self, symbol: SymbolId) -> Option<usize> {
        self.def(symbol)?.top
    }

    fn prelude(&self) -> Option<Prelude> {
        let mut found: Option<Prelude> = None;
        for (symbol, defs) in &self.lift.defs {
            let [LiftDef {
                function:
                    Some(FnFacts {
                        decoding: Some((decoder, bytes)),
                        ..
                    }),
                ..
            }] = defs.as_slice()
            else {
                continue;
            };
            if found.is_some() || self.function(*symbol).is_none() {
                return None;
            }
            let object = self.member_source(*decoder, "TextDecoder")?;
            if self.member_source(*bytes, "Uint8Array")? != object {
                return None;
            }
            let getter = bound_object(self.other(object)?, self.scoping)?;
            found = Some(Prelude {
                sink: *symbol,
                getter,
                object,
                decoder: *decoder,
                bytes: *bytes,
            });
        }
        let prelude = found?;
        self.global_getter(prelude.getter, prelude.object)
            .then_some(prelude)
    }

    fn member_source(&self, symbol: SymbolId, key: &str) -> Option<SymbolId> {
        global_member(self.other(symbol)?, key, self.scoping)
    }

    fn global_getter(&self, getter: SymbolId, object: SymbolId) -> bool {
        let Some(facts) = self.function(getter) else {
            return false;
        };
        let before = match (self.top_index(getter), self.top_index(object)) {
            (Some(at), Some(used)) => at < used,
            _ => false,
        };
        before && matches_get_global_at(self.program, facts.span, &self.names)
    }

    fn pairs(&self, prelude: &Prelude) -> Option<(Vec<Pair>, SymbolId)> {
        let mut pairs = Vec::new();
        let mut packed: Option<SymbolId> = None;
        for symbol in self.lift.defs.keys() {
            let Some((decoder, slices)) = self.function(*symbol).and_then(|f| f.getter) else {
                continue;
            };
            if *packed.get_or_insert(slices) != slices {
                return None;
            }
            let decoding = self.function(decoder)?;
            let closed = decoding
                .outside
                .as_ref()
                .is_some_and(|outside| outside.iter().all(|s| *s == prelude.sink));
            let sinks = decoding.sink == Some(prelude.sink);
            if !sinks || !closed || reads(self.scoping, decoder) != 1 {
                return None;
            }
            pairs.push(Pair {
                getter: *symbol,
                decoder,
            });
        }
        Some((pairs, packed?))
    }

    fn ordered(&self, prelude: &Prelude, packed: SymbolId) -> bool {
        let set = [packed, prelude.object, prelude.decoder, prelude.bytes];
        let Some(indices) = set
            .iter()
            .map(|s| self.top_index(*s))
            .collect::<Option<Vec<usize>>>()
        else {
            return false;
        };
        let last = indices.iter().copied().max().unwrap_or(0);
        (0..last).all(|index| {
            self.lift.top_inert.get(index).copied().unwrap_or(false) || indices.contains(&index)
        })
    }

    fn decode(
        &self,
        pair: &Pair,
        (sink, packed): (SymbolId, &[u16]),
    ) -> Option<Vec<(Span, String)>> {
        let decoder = self.function(pair.decoder)?;
        let sink_name = self.scoping.symbol_name(sink);
        let name = self.scoping.symbol_name(pair.decoder);
        if sink_name == name {
            return None;
        }
        let head = format!(
            "{}function {sink_name}{BYTE_SINK}\nvar {name} = {};\n",
            if decoder.strict {
                "\"use strict\";\n"
            } else {
                ""
            },
            decoder.plain.as_ref()?
        );
        let calls = self.refs.calls_of(pair.getter);
        if calls.len() != reads(self.scoping, pair.getter) {
            return None;
        }
        calls
            .iter()
            .map(|call| {
                let [Some(Const::Num(start)), Some(Const::Num(length))] = call.args.as_slice()
                else {
                    return None;
                };
                let raw = base91::slice(packed, *start, *length).filter(|_| !call.spread)?;
                let script = format!("{head}{name}({});", js_string_literal(&raw));
                let Const::Str(listed) = run(&script)? else {
                    return None;
                };
                let bytes: Vec<u8> = match listed.strip_suffix(',') {
                    Some(list) => list.split(',').map(|b| b.parse::<u8>().ok()).collect(),
                    None => listed.is_empty().then(Vec::new),
                }?;
                Some((call.span, base91::utf8(&bytes)?))
            })
            .collect()
    }

    fn member_satellite(&self, symbol: SymbolId, object: SymbolId) -> bool {
        self.other(symbol).is_some_and(|value| {
            matches!(
                Satellite::of(value, object, self.scoping),
                Some(Satellite::Member)
            )
        })
    }

    fn satellite(&self, symbol: SymbolId, object: SymbolId, dead: &FxHashSet<SymbolId>) -> bool {
        let Some(value) = self.other(symbol) else {
            return false;
        };
        match Satellite::of(value, object, self.scoping) {
            Some(Satellite::Member) => true,
            Some(Satellite::Closure(function)) => self.closed_to(function, dead, object),
            None => false,
        }
    }

    fn closed_to(
        &self,
        function: &Function<'a>,
        dead: &FxHashSet<SymbolId>,
        object: SymbolId,
    ) -> bool {
        let Some(own) = function.scope_id.get() else {
            return false;
        };
        scan_function(function, self.scoping)
            .all
            .iter()
            .all(|(r, name)| match r.symbol {
                None => FIXED.contains(name) && !is_foreign_global(name),
                Some(symbol) => {
                    dead.contains(&symbol)
                        || self.member_satellite(symbol, object)
                        || self
                            .scoping
                            .scope_ancestors(self.scoping.symbol_scope_id(symbol))
                            .any(|scope| scope == own)
                }
            })
    }

    fn uses_inside(&self, dead: &FxHashSet<SymbolId>) -> FxHashMap<SymbolId, usize> {
        let mut counts: FxHashMap<SymbolId, usize> = FxHashMap::default();
        for symbol in dead {
            if let Some(facts) = self.def(*symbol).and_then(|d| d.function.as_ref()) {
                for (used, count) in &facts.reads {
                    *counts.entry(*used).or_default() += count;
                }
                continue;
            }
            let Some(value) = self.other(*symbol) else {
                continue;
            };
            for (r, _) in &scan_expression(value, self.scoping).all {
                if let Some(used) = r.symbol.filter(|_| !r.write) {
                    *counts.entry(used).or_default() += 1;
                }
            }
        }
        counts
    }

    fn removable(&self, dead: &FxHashSet<SymbolId>, folded: &FxHashMap<SymbolId, usize>) -> bool {
        let inside = self.uses_inside(dead);
        dead.iter().all(|symbol| {
            let known =
                inside.get(symbol).copied().unwrap_or(0) + folded.get(symbol).copied().unwrap_or(0);
            self.def(*symbol).is_some() && reads(self.scoping, *symbol) == known
        })
    }

    fn grow(&self, dead: &mut FxHashSet<SymbolId>, object: SymbolId) {
        loop {
            let inside = self.uses_inside(dead);
            let more: Vec<SymbolId> = self
                .values
                .keys()
                .copied()
                .filter(|s| !dead.contains(s))
                .filter(|s| reads(self.scoping, *s) == inside.get(s).copied().unwrap_or(0))
                .filter(|s| self.satellite(*s, object, dead))
                .collect();
            if more.is_empty() {
                return;
            }
            dead.extend(more);
        }
    }
}

fn packed_units(env: &Env<'_, '_, '_>, packed: SymbolId) -> Option<Vec<u16>> {
    match env.other(packed)?.without_parentheses() {
        Expression::StringLiteral(literal) => Some(literal.value.encode_utf16().collect()),
        _ => None,
    }
}

fn lift(program: &Program<'_>, scoping: &Scoping, names: &Names) -> Lift {
    let mut scanner = PairScan {
        source: program.source_text,
        scoping,
        names,
        pairs: Vec::new(),
        root: super::super::root::span(program),
        block: program.span,
        params: None,
        lift: Some(Lift::default()),
        rest: None,
    };
    scanner.visit_program(program);
    scanner.lift.unwrap_or_default()
}

type Folded = (Vec<(Span, String)>, FxHashMap<SymbolId, usize>);

fn fold_all(
    env: &Env<'_, '_, '_>,
    (prelude, packed): (&Prelude, SymbolId),
    pairs: &[Pair],
) -> Option<Folded> {
    let units = packed_units(env, packed)?;
    let mut folds: Vec<(Span, String)> = Vec::new();
    let mut folded: FxHashMap<SymbolId, usize> = FxHashMap::default();
    for pair in pairs {
        let decoded = env.decode(pair, (prelude.sink, &units))?;
        folded.insert(pair.getter, decoded.len());
        folds.extend(decoded);
    }
    let mut spans: Vec<Span> = folds.iter().map(|(span, _)| *span).collect();
    spans.sort_unstable();
    spans.dedup();
    let distinct = spans.len() == folds.len() && spans.iter().all(|s| !s.is_empty());
    distinct.then_some((folds, folded))
}

pub(super) fn analyse<'a>(
    program: &Program<'a>,
    scoping: &Scoping,
    refs: &Refs<'a>,
) -> Option<Lifted> {
    let names = names(program, scoping);
    let lift = lift(program, scoping, &names);
    let env = Env {
        program,
        scoping,
        refs,
        names,
        lift,
        values: top_values(program, scoping),
    };
    let prelude = env.prelude()?;
    let (pairs, packed) = env.pairs(&prelude)?;
    if !env.ordered(&prelude, packed) {
        return None;
    }
    let (folds, folded) = fold_all(&env, (&prelude, packed), &pairs)?;
    let mut dead: FxHashSet<SymbolId> = pairs
        .iter()
        .flat_map(|p| [p.getter, p.decoder])
        .chain([
            packed,
            prelude.sink,
            prelude.getter,
            prelude.object,
            prelude.decoder,
            prelude.bytes,
        ])
        .collect();
    env.grow(&mut dead, prelude.object);
    if !env.removable(&dead, &folded) {
        return None;
    }
    let statements = dead
        .iter()
        .filter_map(|s| env.def(*s).map(|d| (*s, d.statement)))
        .collect();
    let mut bare: Vec<(Span, Vec<SymbolId>)> = Vec::new();
    for symbol in &dead {
        if let Some((span, all)) = env.lift.bare.get(symbol) {
            let whole = all.iter().all(|s| dead.contains(s));
            if whole && !bare.iter().any(|(seen, _)| seen == span) {
                bare.push((*span, all.clone()));
            }
        }
    }
    Some(Lifted {
        folds,
        dead,
        statements,
        bare,
    })
}

pub(super) fn prune<'a>(
    program: &mut Program<'a>,
    dead: &FxHashSet<SymbolId>,
    scoping: &Scoping,
) -> collect::Pruned {
    collect::prune(program, dead, scoping)
}
