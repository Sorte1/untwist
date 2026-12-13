use rustc_hash::{FxHashMap, FxHashSet};

use super::machine::Chain;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Next {
    Goto(i32),
    Fork(i32, i32),
    Throw,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Step {
    Run(usize),
    Throw(usize),
    Break,
    Fork {
        index: usize,
        then: Vec<Step>,
        other: Vec<Step>,
    },
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Node {
    State(usize),
    End,
}

type Reach = FxHashSet<usize>;

struct Graph<'c> {
    chain: &'c Chain,
    end: (i32, i32),
    reach: FxHashMap<usize, Reach>,
    open: FxHashSet<usize>,
    used: FxHashSet<usize>,
}

impl Graph<'_> {
    fn node(&self, state: i32) -> Node {
        if state ^ self.end.0 == self.end.1 {
            return Node::End;
        }
        let index = self
            .chain
            .guards
            .iter()
            .position(|(mask, key)| state ^ mask == *key)
            .unwrap_or(self.chain.guards.len());
        Node::State(index)
    }

    fn successors(&self, index: usize) -> Vec<Node> {
        match self.chain.nexts[index] {
            Next::Goto(state) => vec![self.node(state)],
            Next::Fork(then, other) => vec![self.node(then), self.node(other)],
            Next::Throw => Vec::new(),
        }
    }

    fn descendants(&mut self, node: Node) -> Option<Reach> {
        let Node::State(index) = node else {
            return Some(Reach::default());
        };
        if let Some(known) = self.reach.get(&index) {
            return Some(known.clone());
        }
        if !self.open.insert(index) {
            return None;
        }
        let mut found = Reach::default();
        found.insert(index);
        for successor in self.successors(index) {
            found.extend(self.descendants(successor)?);
        }
        self.open.remove(&index);
        self.reach.insert(index, found.clone());
        Some(found)
    }

    fn join(&mut self, then: Node, other: Node) -> Option<Option<Node>> {
        let left = self.descendants(then)?;
        let right = self.descendants(other)?;
        let mut nearest: Option<(usize, usize)> = None;
        for index in left.intersection(&right) {
            let size = self.reach.get(index).map_or(0, FxHashSet::len);
            if nearest.is_none_or(|(_, best)| size > best) {
                nearest = Some((*index, size));
            }
        }
        Some(nearest.map(|(index, _)| Node::State(index)))
    }

    fn walk(&mut self, mut node: Node, stop: Option<Node>, tail: bool) -> Option<Vec<Step>> {
        let mut steps = Vec::new();
        while Some(node) != stop {
            let Node::State(index) = node else {
                if !tail {
                    steps.push(Step::Break);
                }
                return Some(steps);
            };
            if !self.used.insert(index) {
                return None;
            }
            match self.chain.nexts[index] {
                Next::Goto(state) => {
                    steps.push(Step::Run(index));
                    node = self.node(state);
                }
                Next::Throw => {
                    steps.push(Step::Throw(index));
                    return Some(steps);
                }
                Next::Fork(then, other) => {
                    let (then, other) = (self.node(then), self.node(other));
                    let target = self.join(then, other)?.or(stop);
                    let inner = tail && target.is_none();
                    let then = self.walk(then, target, inner)?;
                    let other = self.walk(other, target, inner)?;
                    steps.push(Step::Fork { index, then, other });
                    let Some(target) = target else {
                        return Some(steps);
                    };
                    node = target;
                }
            }
        }
        Some(steps)
    }
}

pub(super) fn plan(init: i32, end: (i32, i32), chain: &Chain) -> Option<Vec<Step>> {
    let mut graph = Graph {
        chain,
        end,
        reach: FxHashMap::default(),
        open: FxHashSet::default(),
        used: FxHashSet::default(),
    };
    let start = graph.node(init);
    graph.descendants(start)?;
    graph.walk(start, None, true)
}

pub(super) fn breaks(steps: &[Step]) -> bool {
    steps.iter().any(|step| match step {
        Step::Break => true,
        Step::Fork { then, other, .. } => breaks(then) || breaks(other),
        Step::Run(_) | Step::Throw(_) => false,
    })
}
