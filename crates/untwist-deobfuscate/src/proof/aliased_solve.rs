use std::collections::VecDeque;

use oxc_ast::ast::Expression;
use oxc_span::Span;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};

use super::aliased::{
    widened, BuiltinAliases, ANY, DANGER, FOREIGN, GLOBAL, HOSTILE, HOST_CODE, LOST,
    OBJECT_CONSTRUCTOR,
};
use super::aliased_flows::{merge_names, string_array, string_object, written_after_init, Target};

const BUDGET_STRIDE: usize = 1 << 10;
pub(super) const SOLVE_CHUNK: usize = 1 << 8;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Read {
    Value(SymbolId),
    Return(Span),
    Strings(SymbolId),
    Table(SymbolId),
}

type Flow<'p> = (Target, &'p Expression<'p>);
type Install<'p> = (&'p Expression<'p>, Option<&'p Expression<'p>>);

struct Work {
    queue: VecDeque<usize>,
    queued: Vec<bool>,
    readers: FxHashMap<Read, Vec<usize>>,
    seen: FxHashSet<(Read, usize)>,
    popped: usize,
}

impl Work {
    fn all(count: usize) -> Self {
        Self {
            queue: (0..count).collect(),
            queued: vec![true; count],
            readers: FxHashMap::default(),
            seen: FxHashSet::default(),
            popped: 0,
        }
    }

    fn next(&mut self) -> Option<usize> {
        let at = self.queue.pop_front()?;
        self.queued[at] = false;
        self.popped += 1;
        Some(at)
    }

    fn take(&mut self) -> Result<usize, Drained> {
        let at = self.next().ok_or(Drained::Empty)?;
        if self.over_budget() {
            return Err(Drained::OverBudget);
        }
        Ok(at)
    }

    fn over_budget(&self) -> bool {
        self.popped.is_multiple_of(BUDGET_STRIDE) && untwist_core::budget::check().is_err()
    }

    fn push(&mut self, at: usize) {
        if !self.queued[at] {
            self.queued[at] = true;
            self.queue.push_back(at);
        }
    }

    fn read_by(&mut self, at: usize, reads: impl Iterator<Item = Read>) {
        for read in reads {
            if self.seen.insert((read, at)) {
                self.readers.entry(read).or_default().push(at);
            }
        }
    }

    fn wake(&mut self, read: Read) {
        let readers = self.readers.get(&read).cloned().unwrap_or_default();
        for at in readers {
            self.push(at);
        }
    }

    fn wake_all(&mut self) {
        for at in 0..self.queued.len() {
            self.push(at);
        }
    }
}

fn evaluate<R>(
    aliases: &BuiltinAliases<'_>,
    work: &mut Work,
    at: usize,
    run: impl FnOnce() -> R,
) -> R {
    aliases.recording.set(true);
    let result = run();
    aliases.recording.set(false);
    let reads: Vec<Read> = aliases.reads.borrow_mut().drain(..).collect();
    work.read_by(at, reads.into_iter());
    result
}

fn flow_value(aliases: &BuiltinAliases<'_>, (target, expr): &Flow<'_>) -> u16 {
    let mut value = aliases.value(expr);
    if matches!(target, Target::Lost) {
        if let Some(function) = aliases.function_span(expr) {
            value |= aliases.returned(function);
        }
    }
    value
}

enum Woken {
    Nothing,
    One(Read),
    All,
}

fn merge_flow(aliases: &mut BuiltinAliases<'_>, target: &Target, value: u16) -> Woken {
    let own = merge_into(aliases, target, value);
    let exposed = match *target {
        Target::Symbol(symbol) | Target::Pattern(symbol) => aliases.parameters.contains(&symbol),
        _ => false,
    };
    if exposed {
        if let Woken::All = merge_into(aliases, &Target::Lost, flow_added(target, value)) {
            return Woken::All;
        }
    }
    own
}

fn flow_added(target: &Target, value: u16) -> u16 {
    match target {
        Target::Pattern(_) => ANY,
        Target::Lost => value & !(LOST | FOREIGN | HOSTILE | HOST_CODE),
        _ => value & !LOST,
    }
}

fn merge_into(aliases: &mut BuiltinAliases<'_>, target: &Target, value: u16) -> Woken {
    let (slot, woken) = match *target {
        Target::Symbol(symbol) | Target::Pattern(symbol) => (
            aliases.values.entry(symbol).or_insert(0),
            Woken::One(Read::Value(symbol)),
        ),
        Target::Lost => (&mut aliases.lost, Woken::All),
        Target::Return(function) => (
            aliases.returns.entry(function).or_insert(0),
            Woken::One(Read::Return(function)),
        ),
        Target::ThisArgument => (&mut aliases.this_bits, Woken::All),
    };
    let added = flow_added(target, value);
    let merged = *slot | added;
    if merged == *slot {
        return Woken::Nothing;
    }
    *slot = merged;
    woken
}

fn install_this(aliases: &mut BuiltinAliases<'_>, installs: &[Install<'_>]) -> bool {
    let mut changed = false;
    for (object, value) in installs {
        let installs_code = value.is_none_or(|value| aliases.function_span(value).is_some());
        let bits = widened(aliases.value(object)) & (DANGER | OBJECT_CONSTRUCTOR | GLOBAL);
        if installs_code && bits & !aliases.this_bits != 0 {
            aliases.this_bits |= bits;
            changed = true;
        }
    }
    changed
}

fn lose_everything(aliases: &mut BuiltinAliases<'_>, flows: &[Flow<'_>]) {
    for (target, _) in flows {
        match *target {
            Target::Symbol(symbol) | Target::Pattern(symbol) => {
                aliases.values.insert(symbol, ANY);
            }
            Target::Return(function) => {
                aliases.returns.insert(function, ANY);
            }
            Target::Lost | Target::ThisArgument => {}
        }
    }
    aliases.lost = ANY;
    aliases.this_bits = ANY;
}

enum Drained {
    Empty,
    OverBudget,
}

fn drain_bits(
    aliases: &mut BuiltinAliases<'_>,
    work: &mut Work,
    flows: &[Flow<'_>],
    chunk: usize,
) -> Drained {
    loop {
        if let Some(drained) = bits_chunk(aliases, work, flows, chunk.max(1)) {
            return drained;
        }
    }
}

#[inline(never)]
fn bits_chunk(
    aliases: &mut BuiltinAliases<'_>,
    work: &mut Work,
    flows: &[Flow<'_>],
    chunk: usize,
) -> Option<Drained> {
    for _ in 0..chunk {
        let at = match work.take() {
            Ok(at) => at,
            Err(drained) => return Some(drained),
        };
        solve_flow_bits(aliases, work, at, &flows[at]);
    }
    None
}

fn solve_flow_bits(aliases: &mut BuiltinAliases<'_>, work: &mut Work, at: usize, flow: &Flow<'_>) {
    let value = evaluate(aliases, work, at, || flow_value(aliases, flow));
    if value == 0 {
        return;
    }
    match merge_flow(aliases, &flow.0, value) {
        Woken::Nothing => {}
        Woken::One(read) => work.wake(read),
        Woken::All => work.wake_all(),
    }
}

pub(super) fn solve_bits(
    aliases: &mut BuiltinAliases<'_>,
    flows: &[Flow<'_>],
    installs: &[Install<'_>],
    chunk: usize,
) {
    let mut work = Work::all(flows.len());
    loop {
        if let Drained::OverBudget = drain_bits(aliases, &mut work, flows, chunk) {
            return lose_everything(aliases, flows);
        }
        if !install_this(aliases, installs) {
            return;
        }
        work.wake_all();
    }
}

type ArrayInit<'p> = (SymbolId, &'p Expression<'p>);

fn solve_table(
    aliases: &mut BuiltinAliases<'_>,
    work: &mut Work,
    at: usize,
    (symbol, init): &ArrayInit<'_>,
) {
    let names = evaluate(aliases, work, at, || string_array(aliases, init));
    if let Some(names) = names {
        let known = aliases.string_arrays.get(symbol).map_or(0, Vec::len);
        if names.len() != known {
            aliases.string_arrays.insert(*symbol, names);
            work.wake(Read::Table(*symbol));
        }
    }
    let properties = evaluate(aliases, work, at, || string_object(aliases, init));
    if let Some(properties) = properties {
        let size = |map: &FxHashMap<String, Vec<String>>| map.values().map(Vec::len).sum::<usize>();
        let known = aliases.string_objects.get(symbol).map_or(0, size);
        if size(&properties) != known {
            aliases.string_objects.insert(*symbol, properties);
            work.wake(Read::Table(*symbol));
        }
    }
}

fn solve_string_flow(
    aliases: &mut BuiltinAliases<'_>,
    work: &mut Work,
    at: usize,
    (target, expr): &Flow<'_>,
) {
    let symbol = match target {
        Target::Symbol(symbol) => *symbol,
        Target::Pattern(symbol) => {
            if aliases.unknown_strings.insert(*symbol) {
                work.wake(Read::Strings(*symbol));
            }
            return;
        }
        _ => return,
    };
    if aliases.unknown_strings.contains(&symbol) {
        return;
    }
    let previous = aliases.strings.get(&symbol).cloned().unwrap_or_default();
    let size = previous.len();
    let names = evaluate(aliases, work, at, || aliases.key_set(expr));
    match names.and_then(|names| merge_names(previous, names)) {
        Some(names) if names.len() != size => {
            aliases.strings.insert(symbol, names);
            work.wake(Read::Strings(symbol));
        }
        Some(_) => {}
        None => {
            aliases.strings.remove(&symbol);
            aliases.unknown_strings.insert(symbol);
            work.wake(Read::Strings(symbol));
        }
    }
}

pub(super) fn solve_strings(
    aliases: &mut BuiltinAliases<'_>,
    flows: &[Flow<'_>],
    (arrays, escaped): (&[ArrayInit<'_>], &FxHashSet<SymbolId>),
    chunk: usize,
) {
    let arrays: Vec<&ArrayInit<'_>> = arrays
        .iter()
        .filter(|(symbol, _)| {
            !escaped.contains(symbol) && !written_after_init(aliases.scoping, *symbol)
        })
        .collect();
    let mut work = Work::all(arrays.len() + flows.len());
    let pending = (arrays.as_slice(), flows);
    if let Drained::OverBudget = drain_strings(aliases, &mut work, pending, chunk) {
        lose_strings(aliases, flows);
    }
}

fn drain_strings(
    aliases: &mut BuiltinAliases<'_>,
    work: &mut Work,
    pending: (&[&ArrayInit<'_>], &[Flow<'_>]),
    chunk: usize,
) -> Drained {
    loop {
        if let Some(drained) = strings_chunk(aliases, work, pending, chunk.max(1)) {
            return drained;
        }
    }
}

#[inline(never)]
fn strings_chunk(
    aliases: &mut BuiltinAliases<'_>,
    work: &mut Work,
    (arrays, flows): (&[&ArrayInit<'_>], &[Flow<'_>]),
    chunk: usize,
) -> Option<Drained> {
    for _ in 0..chunk {
        let at = match work.take() {
            Ok(at) => at,
            Err(drained) => return Some(drained),
        };
        match arrays.get(at) {
            Some(array) => solve_table(aliases, work, at, array),
            None => solve_string_flow(aliases, work, at, &flows[at - arrays.len()]),
        }
    }
    None
}

fn lose_strings(aliases: &mut BuiltinAliases<'_>, flows: &[Flow<'_>]) {
    aliases.strings.clear();
    aliases.string_arrays.clear();
    aliases.string_objects.clear();
    for (target, _) in flows {
        if let Target::Symbol(symbol) | Target::Pattern(symbol) = target {
            aliases.unknown_strings.insert(*symbol);
        }
    }
}
