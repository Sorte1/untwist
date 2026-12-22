use std::collections::VecDeque;

use rustc_hash::FxHashMap;

use super::gen_graph::{Edge, Graph, Ix, Lead, State, Tail};
use super::gen_spine::{Exit, Op};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Body,
    Catch,
    Finally,
}

pub type Place = Vec<(usize, Part)>;

const MAX_NESTING: usize = 64;

#[derive(Debug)]
pub enum Item {
    Node(Ix),
    Region(usize),
}

#[derive(Debug, Default)]
pub struct Parts {
    pub body: Vec<Item>,
    pub catch: Vec<Item>,
    pub finally: Vec<Item>,
}

#[derive(Debug)]
pub struct Region {
    pub start: Ix,
    pub catch: Option<(Ix, u32)>,
    pub finally: Option<(Ix, u32)>,
    pub end: Ix,
    pub outer: Place,
    pub parts: Parts,
}

pub struct Layout {
    pub order: Vec<Ix>,
    pub regions: Vec<Region>,
    pub places: FxHashMap<Ix, Place>,
}

impl Layout {
    pub fn region_started_by(&self, ix: Ix) -> Option<usize> {
        self.regions.iter().position(|region| region.start == ix)
    }

    fn started_by(&self, ix: Ix) -> Option<&Region> {
        self.regions.get(self.region_started_by(ix)?)
    }

    pub fn finally_of(&self, ix: Ix) -> Option<&Region> {
        self.regions
            .iter()
            .find(|region| region.finally.map(|(node, _)| node) == Some(ix))
    }

    pub fn catch_of(&self, ix: Ix) -> Option<&Region> {
        self.regions
            .iter()
            .find(|region| region.catch.map(|(node, _)| node) == Some(ix))
    }

    fn last_position(&self, index: usize) -> Option<usize> {
        self.order.iter().rposition(|ix| {
            self.places
                .get(ix)
                .is_some_and(|place| place.iter().any(|(region, _)| *region == index))
        })
    }

    pub fn spots(&self) -> Option<Vec<Spot>> {
        let mut landings: Vec<Vec<usize>> = vec![Vec::new(); self.order.len()];
        for (index, region) in self.regions.iter().enumerate() {
            let last = self.last_position(index)?;
            if self.order.get(last + 1) != Some(&region.end) {
                landings.get_mut(last)?.push(index);
            }
        }
        let mut spots = Vec::new();
        for (ix, mut ended) in self.order.iter().zip(landings) {
            spots.push(Spot::Node(*ix));
            ended.sort_by_key(|index| std::cmp::Reverse(self.regions[*index].outer.len()));
            spots.extend(ended.into_iter().map(Spot::Landing));
        }
        Some(spots)
    }

    pub fn completes(&self, from: Ix, edge: Edge) -> Option<usize> {
        let (index, part) = self.places.get(&from)?.last().copied()?;
        let region = self.regions.get(index)?;
        let finally = region.finally.map(|(ix, _)| ix);
        let done = match edge {
            Edge::Plain(target) => finally == Some(target),
            Edge::LeaveTry(target, _) => finally == Some(target) || region.end == target,
            Edge::LeaveFinally(_) | Edge::Through(..) => false,
        };
        (part != Part::Finally && done).then_some(index)
    }

    fn handler_entry(&self, ix: Ix) -> bool {
        self.finally_of(ix).is_some() || self.catch_of(ix).is_some()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Spot {
    Node(Ix),
    Landing(usize),
}

fn try_op(lead: Lead) -> Option<(Option<u32>, Option<u32>)> {
    match lead {
        Lead::Op(Op::TryStart { catch, finally }) if catch != 0 => {
            Some((Some(catch), finally.filter(|f| *f != 0)))
        }
        Lead::Op(Op::FinallyOnly(finally)) if finally != 0 => Some((None, Some(finally))),
        _ => None,
    }
}

type Nesting<'p> = &'p [(usize, Part)];

#[derive(Clone, Copy)]
struct Leaving {
    ix: Ix,
    through: Option<u32>,
}

impl Leaving {
    fn plain(ix: Ix) -> Self {
        Self { ix, through: None }
    }
}

fn enclosing_finally(regions: &[Region], place: Nesting<'_>) -> Option<u32> {
    for (index, part) in place.iter().rev() {
        let region = regions.get(*index)?;
        match region.finally {
            Some((_, address)) if *part != Part::Finally => return Some(address),
            _ => {}
        }
    }
    Some(0)
}

struct Placer<'g> {
    graph: &'g Graph,
    regions: Vec<Region>,
    places: FxHashMap<Ix, Place>,
    budget: usize,
}

impl Placer<'_> {
    fn is_try(&self, ix: Ix) -> bool {
        self.graph
            .nodes
            .get(ix)
            .is_some_and(|node| try_op(node.lead).is_some())
    }

    fn put(&mut self, ix: Ix, place: &Place) -> Option<()> {
        self.budget = self.budget.checked_sub(1)?;
        self.graph.post.get(ix)?.as_ref()?;
        if self.places.insert(ix, place.clone()).is_some() {
            return None;
        }
        Some(())
    }

    fn part(
        &mut self,
        (entry, own): (Ix, bool),
        stops: &[Ix],
        place: &Place,
        items: &mut Vec<Item>,
    ) -> Option<Vec<Leaving>> {
        let finally = enclosing_finally(&self.regions, place)?;
        let stays = |leaving: &Leaving| leaving.through.is_none_or(|target| finally < target);
        let mut queue = VecDeque::from([entry]);
        let mut exits = Vec::new();
        let mut first = true;
        while let Some(ix) = queue.pop_front() {
            let opening = first;
            first = false;
            if !opening
                && (ix == self.graph.end || stops.contains(&ix) || self.places.contains_key(&ix))
            {
                exits.push(Leaving::plain(ix));
                continue;
            }
            if !(opening && own) && self.is_try(ix) {
                let (index, end, leaving) = self.region(ix, place)?;
                items.push(Item::Region(index));
                queue.push_back(end);
                let (inner, outer): (Vec<Leaving>, Vec<Leaving>) =
                    leaving.into_iter().partition(stays);
                queue.extend(inner.into_iter().map(|leaving| leaving.ix));
                exits.extend(outer);
                continue;
            }
            self.put(ix, place)?;
            items.push(Item::Node(ix));
            for edge in self.graph.edges(ix)? {
                match edge {
                    Edge::Plain(target) => queue.push_back(target),
                    Edge::LeaveTry(target, _) | Edge::LeaveFinally(target) => {
                        exits.push(Leaving::plain(target));
                    }
                    Edge::Through(target, address) => {
                        let leaving = Leaving {
                            ix: target,
                            through: Some(address),
                        };
                        match stays(&leaving) {
                            true => queue.push_back(target),
                            false => exits.push(leaving),
                        }
                    }
                }
            }
        }
        Some(exits)
    }

    fn targets(&self, items: &[Item], finally: bool) -> Option<Vec<Ix>> {
        let mut out = Vec::new();
        for item in items {
            let Item::Node(ix) = item else {
                continue;
            };
            match self.graph.nodes.get(*ix)?.tail {
                Tail::Exit(Exit::LeaveFinally(next, _)) if finally => {
                    out.push(self.graph.node_of(next)?);
                }
                Tail::Exit(Exit::LeaveTry { next, .. }) if !finally => {
                    out.push(self.graph.node_of(next)?);
                }
                _ => {}
            }
        }
        out.sort_unstable();
        out.dedup();
        Some(out)
    }

    fn handler(&self, address: Option<u32>) -> Option<Option<(Ix, u32)>> {
        match address {
            None => Some(None),
            Some(address) => Some(Some((self.graph.node_of(address)?, address))),
        }
    }

    fn region(&mut self, start: Ix, outer: &Place) -> Option<(usize, Ix, Vec<Leaving>)> {
        self.budget = self.budget.checked_sub(1)?;
        (outer.len() < MAX_NESTING && self.regions.iter().all(|region| region.start != start))
            .then_some(())?;
        let (catch, finally) = try_op(self.graph.nodes.get(start)?.lead)?;
        let catch = self.handler(catch)?;
        let finally = self.handler(finally)?;
        let index = self.regions.len();
        self.regions.push(Region {
            start,
            catch,
            finally,
            end: usize::MAX,
            outer: outer.clone(),
            parts: Parts::default(),
        });
        let inside = |part: Part| {
            let mut place = outer.clone();
            place.push((index, part));
            place
        };
        let mut stops: Vec<Ix> = catch
            .iter()
            .chain(finally.iter())
            .map(|(ix, _)| *ix)
            .collect();
        let mut parts = Parts::default();
        let mut leaving = Vec::new();
        let end = match finally {
            Some((entry, _)) => {
                leaving.extend(self.part(
                    (entry, false),
                    &[],
                    &inside(Part::Finally),
                    &mut parts.finally,
                )?);
                let end = single(self.targets(&parts.finally, true)?)?;
                stops.push(end);
                leaving.extend(self.part(
                    (start, true),
                    &stops,
                    &inside(Part::Body),
                    &mut parts.body,
                )?);
                end
            }
            None => {
                leaving.extend(self.part(
                    (start, true),
                    &stops,
                    &inside(Part::Body),
                    &mut parts.body,
                )?);
                let end = single(self.targets(&parts.body, false)?)?;
                stops.push(end);
                end
            }
        };
        if let Some((entry, _)) = catch {
            leaving.extend(self.part(
                (entry, false),
                &stops,
                &inside(Part::Catch),
                &mut parts.catch,
            )?);
        }
        let region = self.regions.get_mut(index)?;
        region.end = end;
        region.parts = parts;
        leaving.retain(|leaving| leaving.ix != end && !stops.contains(&leaving.ix));
        Some((index, end, leaving))
    }
}

fn single(targets: Vec<Ix>) -> Option<Ix> {
    match targets.as_slice() {
        [one] => Some(*one),
        _ => None,
    }
}

fn flatten(items: &[Item], regions: &[Region], out: &mut Vec<Ix>) -> Option<()> {
    for item in items {
        match item {
            Item::Node(ix) => out.push(*ix),
            Item::Region(index) => {
                let parts = &regions.get(*index)?.parts;
                flatten(&parts.body, regions, out)?;
                flatten(&parts.catch, regions, out)?;
                flatten(&parts.finally, regions, out)?;
            }
        }
    }
    Some(())
}

pub fn layout(graph: &Graph) -> Option<Layout> {
    let mut placer = Placer {
        graph,
        regions: Vec::new(),
        places: FxHashMap::default(),
        budget: graph.nodes.len() * 4 + 16,
    };
    let top: Place = Vec::new();
    let mut items = Vec::new();
    let mut queue = vec![graph.entry];
    while let Some(ix) = queue.pop() {
        if placer.places.contains_key(&ix) || ix == graph.end {
            continue;
        }
        let leaving = placer.part((ix, false), &[], &top, &mut items)?;
        queue.extend(leaving.into_iter().map(|leaving| leaving.ix));
    }
    let mut order = Vec::new();
    flatten(&items, &placer.regions, &mut order)?;
    (order.first() == Some(&graph.entry) || placer.regions.iter().any(|r| r.start == graph.entry))
        .then_some(())?;
    if graph.end != usize::MAX {
        order.push(graph.end);
        placer.places.insert(graph.end, top);
    }
    Some(Layout {
        order,
        regions: placer.regions,
        places: placer.places,
    })
}

fn part_state(region: &Region, part: Part, outer: State) -> State {
    let own = region.finally.map(|(_, address)| address);
    match part {
        Part::Body => (
            region.catch.map_or(0, |(_, address)| address),
            own.unwrap_or(outer.1),
        ),
        Part::Catch => (
            if own.is_some() { 0 } else { outer.0 },
            own.unwrap_or(outer.1),
        ),
        Part::Finally => outer,
    }
}

fn expected(layout: &Layout, place: &Place) -> Option<State> {
    let mut state = (0, 0);
    for (index, part) in place {
        state = part_state(layout.regions.get(*index)?, *part, state);
    }
    Some(state)
}

fn finally_depth(layout: &Layout, ix: Ix) -> Option<u32> {
    let place = layout.places.get(&ix)?;
    let finals = place
        .iter()
        .filter(|(_, part)| *part == Part::Finally)
        .count();
    u32::try_from(finals.checked_sub(1)?).ok()
}

fn depth_fits(graph: &Graph, layout: &Layout, ix: Ix) -> bool {
    let Some(node) = graph.nodes.get(ix) else {
        return false;
    };
    match node.tail {
        Tail::Exit(Exit::LeaveFinally(_, depth)) => finally_depth(layout, ix) == Some(depth),
        _ => true,
    }
}

fn leads_fit(graph: &Graph, layout: &Layout, ix: Ix) -> bool {
    let Some(node) = graph.nodes.get(ix) else {
        return false;
    };
    let lead_ok = match node.lead {
        Lead::Plain => !layout.handler_entry(ix) && layout.started_by(ix).is_none(),
        Lead::Op(Op::EnterFinally { depth, .. }) => {
            layout.finally_of(ix).is_some() && finally_depth(layout, ix) == Some(depth)
        }
        Lead::Op(_) => layout.started_by(ix).is_some(),
        Lead::Catch(..) => layout.catch_of(ix).is_some(),
    };
    lead_ok
        && layout
            .finally_of(ix)
            .is_none_or(|_| matches!(node.lead, Lead::Op(Op::EnterFinally { .. })))
}

fn context(layout: &Layout, ix: Ix) -> Option<&Place> {
    match layout.started_by(ix) {
        Some(region) => Some(&region.outer),
        None => layout.places.get(&ix),
    }
}

fn passes(layout: &Layout, (exited, to): (Nesting<'_>, Nesting<'_>), address: u32) -> Option<bool> {
    let mut crossed = true;
    for (index, part) in exited {
        if let (Some((_, finally)), true) =
            (layout.regions.get(*index)?.finally, *part != Part::Finally)
        {
            crossed &= finally >= address;
        }
    }
    Some(crossed && enclosing_finally(&layout.regions, to)? < address)
}

pub fn jump(layout: &Layout, from: Ix, edge: Edge) -> Option<Ix> {
    let place = layout.places.get(&from)?;
    let innermost = place.last().copied();
    let mut target = edge.target();
    let mut completion = false;
    if let (Some((index, part)), Edge::Plain(_) | Edge::LeaveTry(..)) = (innermost, edge) {
        let region = layout.regions.get(index)?;
        if part != Part::Finally && region.finally.map(|(ix, _)| ix) == Some(target) {
            target = region.end;
            completion = true;
        }
    }
    if let Edge::LeaveFinally(_) = edge {
        let (index, part) = innermost?;
        let region = layout.regions.get(index)?;
        (part == Part::Finally && region.end == target).then_some(())?;
        completion = true;
    } else if layout.handler_entry(target) {
        return None;
    }
    let to = context(layout, target)?;
    (to.len() <= place.len() && place.get(..to.len())? == to.as_slice()).then_some(())?;
    let exited = place.get(to.len()..)?;
    if let Edge::Through(_, address) = edge {
        return passes(layout, (exited, to), address)?.then_some(target);
    }
    for (depth, (index, part)) in exited.iter().rev().enumerate() {
        let region = layout.regions.get(*index)?;
        let guarded = region.finally.is_some() || *part == Part::Finally;
        if guarded && !(completion && depth == 0 && exited.len() == 1) {
            return None;
        }
    }
    Some(target)
}

pub fn validate(graph: &Graph, layout: &Layout) -> bool {
    layout.order.iter().all(|ix| {
        if *ix == graph.end {
            return true;
        }
        let Some(place) = layout.places.get(ix) else {
            return false;
        };
        let states = expected(layout, place) == graph.post.get(*ix).copied().flatten();
        let edges = graph.edges(*ix).is_some_and(|edges| {
            edges
                .into_iter()
                .all(|edge| jump(layout, *ix, edge).is_some())
        });
        states && edges && leads_fit(graph, layout, *ix) && depth_fits(graph, layout, *ix)
    })
}
