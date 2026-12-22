use rustc_hash::FxHashMap;

use super::gen_spine::{Exit, ExprId, LeafId, Op, Sp, Spine};

pub type Id = u32;

pub const STOP: Id = 0;
pub const FALL_OFF: Id = 1;
pub const END: Id = 2;

const FUEL: u32 = 20_000;
const ADDRESSES: usize = 512;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Ev {
    Stop,
    FallOff,
    End,
    Leaf(LeafId, Id),
    CatchLeaf(LeafId, u32, Id),
    Op(Op, Id),
    Branch(ExprId, Id, Id),
    Exit(Exit),
}

impl Ev {
    pub fn next(self) -> Option<Id> {
        match self {
            Ev::Leaf(_, next) | Ev::CatchLeaf(_, _, next) | Ev::Op(_, next) => Some(next),
            _ => None,
        }
    }
}

#[derive(Clone)]
enum Frame<'s> {
    List(&'s [Sp], usize),
    Cases(&'s [(Option<u32>, Vec<Sp>)], usize, usize),
}

pub struct Trace {
    pub events: Vec<Ev>,
    pub entries: FxHashMap<u32, Id>,
}

struct Tracer<'s> {
    body: &'s [Sp],
    thrown: &'s [bool],
    events: Vec<Ev>,
    index: FxHashMap<Ev, Id>,
    arms: FxHashMap<(ExprId, bool, Id), Id>,
    fuel: u32,
}

fn next_item<'s>(frames: &mut Vec<Frame<'s>>) -> Option<&'s Sp> {
    loop {
        match frames.last_mut()? {
            Frame::List(items, at) => {
                if let Some(item) = items.get(*at) {
                    *at += 1;
                    return Some(item);
                }
                frames.pop();
            }
            Frame::Cases(cases, case, at) => {
                let list = &cases.get(*case)?.1;
                if let Some(item) = list.get(*at) {
                    *at += 1;
                    return Some(item);
                }
                if *case + 1 < cases.len() {
                    *case += 1;
                    *at = 0;
                } else {
                    frames.pop();
                }
            }
        }
    }
}

fn break_out(frames: &mut Vec<Frame<'_>>) -> Option<()> {
    loop {
        if let Frame::Cases(..) = frames.pop()? {
            return Some(());
        }
    }
}

fn chosen(cases: &[(Option<u32>, Vec<Sp>)], address: u32) -> Option<usize> {
    cases
        .iter()
        .position(|(test, _)| *test == Some(address))
        .or_else(|| cases.iter().position(|(test, _)| test.is_none()))
}

impl<'s> Tracer<'s> {
    fn own_exit(&mut self, arm: (ExprId, bool), id: Id) -> Option<Id> {
        let event = *self.events.get(id as usize)?;
        if !matches!(event, Ev::Exit(_)) {
            return Some(id);
        }
        if let Some(own) = self.arms.get(&(arm.0, arm.1, id)) {
            return Some(*own);
        }
        let own = Id::try_from(self.events.len()).ok()?;
        self.events.push(event);
        self.arms.insert((arm.0, arm.1, id), own);
        Some(own)
    }

    fn intern(&mut self, event: Ev) -> Option<Id> {
        if let Some(id) = self.index.get(&event) {
            return Some(*id);
        }
        let id = Id::try_from(self.events.len()).ok()?;
        self.events.push(event);
        self.index.insert(event, id);
        Some(id)
    }

    fn run(&mut self, mut frames: Vec<Frame<'s>>, address: u32) -> Option<Id> {
        self.fuel = self.fuel.checked_sub(1)?;
        let Some(item) = next_item(&mut frames) else {
            return Some(FALL_OFF);
        };
        match item {
            Sp::Leaf(id) => {
                let rest = if *self.thrown.get(*id)? {
                    STOP
                } else {
                    self.run(frames, address)?
                };
                self.intern(Ev::Leaf(*id, rest))
            }
            Sp::CatchLeaf(id, catch) => {
                let rest = self.run(frames, address)?;
                self.intern(Ev::CatchLeaf(*id, *catch, rest))
            }
            Sp::Op(op) => {
                let rest = self.run(frames, address)?;
                self.intern(Ev::Op(*op, rest))
            }
            Sp::Exit(exit) => self.intern(Ev::Exit(*exit)),
            Sp::Settle(exit) => {
                let rest = self.run(frames, address)?;
                (rest == FALL_OFF).then_some(())?;
                self.intern(Ev::Exit(*exit))
            }
            Sp::Break => {
                break_out(&mut frames)?;
                self.run(frames, address)
            }
            Sp::AddrIf {
                test,
                then,
                otherwise,
            } => {
                let arm = if test.holds(address) { then } else { otherwise };
                frames.push(Frame::List(arm, 0));
                self.run(frames, address)
            }
            Sp::If {
                test,
                then,
                otherwise,
            } => {
                let mut left = frames.clone();
                left.push(Frame::List(then, 0));
                let then = self.run(left, address)?;
                let then = self.own_exit((*test, true), then)?;
                frames.push(Frame::List(otherwise, 0));
                let otherwise = self.run(frames, address)?;
                let otherwise = self.own_exit((*test, false), otherwise)?;
                self.intern(Ev::Branch(*test, then, otherwise))
            }
            Sp::Switch(cases) => {
                if let Some(case) = chosen(cases, address) {
                    frames.push(Frame::Cases(cases, case, 0));
                }
                self.run(frames, address)
            }
        }
    }

    fn entry(&mut self, address: u32) -> Option<Id> {
        if address == 0 {
            return Some(END);
        }
        let id = self.run(vec![Frame::List(self.body, 0)], address)?;
        (id != FALL_OFF && id != STOP).then_some(id)
    }
}

fn targets(event: Ev, out: &mut Vec<u32>) {
    match event {
        Ev::CatchLeaf(_, catch, _) => out.push(catch),
        Ev::Op(Op::TryStart { catch, finally }, _) => {
            out.push(catch);
            out.extend(finally);
        }
        Ev::Op(Op::FinallyOnly(finally), _) => out.push(finally),
        Ev::Op(Op::EnterFinally { catch, finally, .. }, _) => {
            out.push(catch);
            out.push(finally);
        }
        Ev::Exit(Exit::Yield { resume, .. }) => out.push(resume),
        Ev::Exit(Exit::Goto(next) | Exit::LeaveFinally(next, _) | Exit::Through(next)) => {
            out.push(next);
        }
        Ev::Exit(Exit::LeaveTry { next, catch }) => {
            out.push(next);
            out.push(catch);
        }
        _ => {}
    }
}

pub fn trace(spine: &Spine<'_>) -> Option<Trace> {
    let mut tracer = Tracer {
        body: &spine.body,
        thrown: &spine.thrown,
        events: Vec::new(),
        index: FxHashMap::default(),
        arms: FxHashMap::default(),
        fuel: FUEL,
    };
    for event in [Ev::Stop, Ev::FallOff, Ev::End] {
        tracer.intern(event)?;
    }
    let mut entries = FxHashMap::default();
    let mut pending = vec![1u32];
    while let Some(address) = pending.pop() {
        if entries.contains_key(&address) {
            continue;
        }
        (entries.len() < ADDRESSES).then_some(())?;
        let id = tracer.entry(address)?;
        entries.insert(address, id);
        let mut found = Vec::new();
        targets_from(&tracer.events, id, &mut found);
        pending.extend(
            found
                .into_iter()
                .filter(|target| !entries.contains_key(target)),
        );
    }
    let falls = tracer.events.iter().any(|event| {
        event.next() == Some(FALL_OFF)
            || matches!(event, Ev::Branch(_, a, b) if *a == FALL_OFF || *b == FALL_OFF)
    });
    (!falls).then_some(Trace {
        events: tracer.events,
        entries,
    })
}

fn targets_from(events: &[Ev], start: Id, out: &mut Vec<u32>) {
    let mut stack = vec![start];
    let mut seen = rustc_hash::FxHashSet::default();
    while let Some(id) = stack.pop() {
        if !seen.insert(id) {
            continue;
        }
        let Some(event) = events.get(id as usize).copied() else {
            continue;
        };
        targets(event, out);
        stack.extend(event.next());
        if let Ev::Branch(_, a, b) = event {
            stack.push(a);
            stack.push(b);
        }
    }
}
