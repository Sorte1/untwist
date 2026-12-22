use rustc_hash::{FxHashMap, FxHashSet};

use super::gen_spine::{Exit, ExprId, LeafId, Op};
use super::gen_trace::{Ev, Id, Trace, END, FALL_OFF, STOP};

pub type Ix = usize;

pub type State = (u32, u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lead {
    Plain,
    Op(Op),
    Catch(LeafId, u32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tail {
    Goto(Ix),
    Branch(ExprId, Ix, Ix),
    Exit(Exit),
    Stop,
    Finish,
}

#[derive(Debug)]
pub struct Node {
    pub lead: Lead,
    pub leaves: Vec<LeafId>,
    pub tail: Tail,
}

pub struct Graph {
    pub nodes: Vec<Node>,
    pub addresses: FxHashMap<u32, Ix>,
    pub entry: Ix,
    pub end: Ix,
    pub post: Vec<Option<State>>,
    pub incoming: Vec<Option<State>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    Plain(Ix),
    LeaveTry(Ix, u32),
    LeaveFinally(Ix),
    Through(Ix, u32),
}

impl Edge {
    pub fn target(self) -> Ix {
        match self {
            Edge::Plain(target)
            | Edge::LeaveTry(target, _)
            | Edge::LeaveFinally(target)
            | Edge::Through(target, _) => target,
        }
    }
}

impl Graph {
    pub fn node_of(&self, address: u32) -> Option<Ix> {
        self.addresses.get(&address).copied()
    }

    pub fn edges(&self, ix: Ix) -> Option<Vec<Edge>> {
        Some(match self.nodes.get(ix)?.tail {
            Tail::Goto(target) => vec![Edge::Plain(target)],
            Tail::Branch(_, then, otherwise) => vec![Edge::Plain(then), Edge::Plain(otherwise)],
            Tail::Exit(Exit::Yield { resume, .. }) => vec![Edge::Plain(self.node_of(resume)?)],
            Tail::Exit(Exit::Goto(next)) => vec![Edge::Plain(self.node_of(next)?)],
            Tail::Exit(Exit::LeaveTry { next, catch }) => {
                vec![Edge::LeaveTry(self.node_of(next)?, catch)]
            }
            Tail::Exit(Exit::LeaveFinally(next, _)) => {
                vec![Edge::LeaveFinally(self.node_of(next)?)]
            }
            Tail::Exit(Exit::Through(next)) => vec![Edge::Through(self.node_of(next)?, next)],
            Tail::Exit(Exit::Return(_)) | Tail::Stop | Tail::Finish => Vec::new(),
        })
    }
}

fn children(event: Ev) -> Vec<Id> {
    match event {
        Ev::Branch(_, then, otherwise) => vec![then, otherwise],
        other => other.next().into_iter().collect(),
    }
}

fn cuts(trace: &Trace) -> Option<FxHashSet<Id>> {
    let mut degree: FxHashMap<Id, u32> = FxHashMap::default();
    let mut cut: FxHashSet<Id> = trace.entries.values().copied().collect();
    let mut seen = FxHashSet::default();
    let mut stack: Vec<Id> = trace.entries.values().copied().collect();
    while let Some(id) = stack.pop() {
        if !seen.insert(id) {
            continue;
        }
        let event = *trace.events.get(id as usize)?;
        if matches!(event, Ev::Op(Op::TryStart { .. } | Op::FinallyOnly(_), _)) {
            cut.insert(id);
        }
        if let Ev::Branch(_, then, otherwise) = event {
            cut.insert(then);
            cut.insert(otherwise);
        }
        for child in children(event) {
            *degree.entry(child).or_default() += 1;
            stack.push(child);
        }
    }
    cut.extend(
        degree
            .into_iter()
            .filter(|(_, count)| *count > 1)
            .map(|(id, _)| id),
    );
    cut.remove(&STOP);
    (!cut.contains(&FALL_OFF)).then_some(cut)
}

struct Cutter<'t> {
    trace: &'t Trace,
    cuts: FxHashSet<Id>,
    index: FxHashMap<Id, Ix>,
}

impl Cutter<'_> {
    fn ix(&self, id: Id) -> Option<Ix> {
        self.index.get(&id).copied()
    }

    fn node(&self, start: Id) -> Option<Node> {
        let mut id = start;
        let mut lead = Lead::Plain;
        let mut leaves = Vec::new();
        loop {
            if id != start && self.cuts.contains(&id) {
                return Some(Node {
                    lead,
                    leaves,
                    tail: Tail::Goto(self.ix(id)?),
                });
            }
            let first = id == start;
            let tail = match *self.trace.events.get(id as usize)? {
                Ev::Stop => Tail::Stop,
                Ev::FallOff => return None,
                Ev::End => Tail::Finish,
                Ev::Leaf(leaf, next) => {
                    leaves.push(leaf);
                    id = next;
                    continue;
                }
                Ev::CatchLeaf(leaf, catch, next) if first => {
                    lead = Lead::Catch(leaf, catch);
                    id = next;
                    continue;
                }
                Ev::Op(op, next) if first => {
                    lead = Lead::Op(op);
                    id = next;
                    continue;
                }
                Ev::CatchLeaf(..) | Ev::Op(..) => return None,
                Ev::Branch(test, then, otherwise) => {
                    Tail::Branch(test, self.ix(then)?, self.ix(otherwise)?)
                }
                Ev::Exit(exit) => Tail::Exit(exit),
            };
            return Some(Node { lead, leaves, tail });
        }
    }
}

fn apply(lead: Lead, incoming: State) -> State {
    match lead {
        Lead::Plain => incoming,
        Lead::Op(Op::TryStart { catch, finally }) => (catch, finally.unwrap_or(incoming.1)),
        Lead::Op(Op::FinallyOnly(finally)) => (0, finally),
        Lead::Op(Op::EnterFinally { catch, finally, .. }) => (catch, finally),
        Lead::Catch(_, catch) => (catch, incoming.1),
    }
}

impl Graph {
    fn after_finally_blocks(&self, post: State, target: u32) -> Option<State> {
        let mut state = post;
        for _ in 0..=self.nodes.len() {
            if state.1 < target {
                return Some(state);
            }
            let entry = self.nodes.get(self.node_of(state.1)?)?;
            let Lead::Op(Op::EnterFinally { catch, finally, .. }) = entry.lead else {
                return None;
            };
            state = (catch, finally);
        }
        None
    }

    fn arrival(&self, edge: Edge, post: State) -> Option<(Ix, State)> {
        Some(match edge {
            Edge::LeaveTry(target, catch) => (target, (catch, post.1)),
            Edge::Through(target, address) => (target, self.after_finally_blocks(post, address)?),
            other => (other.target(), post),
        })
    }

    fn flows(&self, ix: Ix, post: State) -> Option<Vec<(Ix, State)>> {
        let mut out: Vec<(Ix, State)> = self
            .edges(ix)?
            .into_iter()
            .map(|edge| self.arrival(edge, post))
            .collect::<Option<_>>()?;
        let node = self.nodes.get(ix)?;
        let runs_finally = match node.tail {
            Tail::Exit(Exit::Return(_)) => post.1 != 0,
            Tail::Exit(Exit::Through(target)) => post.1 >= target,
            _ => false,
        };
        if runs_finally {
            out.push((self.node_of(post.1)?, post));
        }
        let handler = if post.0 != 0 { post.0 } else { post.1 };
        if handler != 0 && node.tail != Tail::Finish {
            out.push((self.node_of(handler)?, post));
        }
        Some(out)
    }

    fn settle(&mut self) -> Option<()> {
        let mut pending = vec![(self.entry, (0, 0))];
        while let Some((ix, incoming)) = pending.pop() {
            let lead = self.nodes.get(ix)?.lead;
            let post = apply(lead, incoming);
            match self.post.get(ix)?.as_ref() {
                Some(known) if *known == post => continue,
                Some(_) => return None,
                None => {}
            }
            *self.post.get_mut(ix)? = Some(post);
            *self.incoming.get_mut(ix)? = Some(incoming);
            pending.extend(self.flows(ix, post)?);
        }
        Some(())
    }
}

pub fn graph(trace: &Trace) -> Option<Graph> {
    let cuts = cuts(trace)?;
    let mut order: Vec<Id> = cuts.iter().copied().collect();
    order.sort_unstable();
    let index: FxHashMap<Id, Ix> = order.iter().enumerate().map(|(ix, id)| (*id, ix)).collect();
    let cutter = Cutter { trace, cuts, index };
    let nodes = order
        .iter()
        .map(|id| cutter.node(*id))
        .collect::<Option<Vec<Node>>>()?;
    let addresses = trace
        .entries
        .iter()
        .map(|(address, id)| Some((*address, cutter.ix(*id)?)))
        .collect::<Option<FxHashMap<u32, Ix>>>()?;
    let count = nodes.len();
    let mut graph = Graph {
        entry: *addresses.get(&1)?,
        end: cutter.ix(END).unwrap_or(usize::MAX),
        nodes,
        addresses,
        post: vec![None; count],
        incoming: vec![None; count],
    };
    graph.settle()?;
    Some(graph)
}
