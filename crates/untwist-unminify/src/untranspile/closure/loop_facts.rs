use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_span::{GetSpan, Span};
use oxc_syntax::operator::{AssignmentOperator, UnaryOperator};
use oxc_syntax::scope::ScopeFlags;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};
use untwist_core::ast_util::prop::through_chain;
use untwist_core::visit_js::{walk_js, VisitJs};

use super::loop_shape::{candidate, iife_of, Shape};

#[derive(Clone, Copy)]
enum Track {
    Object(usize),
    Param(usize),
    After(usize),
}

pub struct LoopObject {
    pub shape: Shape,
    span: Span,
    init: Span,
    body: Span,
    home: Option<Span>,
    labeled: bool,
}

pub struct Iife {
    pub span: Span,
    loops: Vec<usize>,
    params: Vec<SymbolId>,
}

#[derive(Default)]
struct Count {
    seen: usize,
    classified: usize,
    bad: bool,
}

pub struct Facts {
    pub loops: Vec<LoopObject>,
    pub iifes: Vec<Iife>,
    pub members: FxHashMap<Span, (usize, String)>,
    pub ok: Vec<bool>,
}

struct Gather<'s> {
    scoping: &'s Scoping,
    homes: Vec<Span>,
    labeled: FxHashSet<Span>,
    tracked: FxHashMap<SymbolId, Track>,
    counts: FxHashMap<SymbolId, Count>,
    args: FxHashSet<Span>,
    loops: Vec<LoopObject>,
    iifes: Vec<Iife>,
    members: FxHashMap<Span, (usize, String)>,
}

fn inside(outer: Span, inner: Span) -> bool {
    outer.start <= inner.start && inner.end <= outer.end
}

impl Gather<'_> {
    fn symbol_of(&self, expression: &Expression<'_>) -> Option<(SymbolId, Track)> {
        let Expression::Identifier(id) = expression.without_parentheses() else {
            return None;
        };
        let symbol = id
            .reference_id
            .get()
            .and_then(|reference| self.scoping.get_reference(reference).symbol_id())?;
        self.tracked.get(&symbol).map(|track| (symbol, *track))
    }

    fn count(&mut self, symbol: SymbolId) -> &mut Count {
        self.counts.entry(symbol).or_default()
    }

    fn at_home(&self, index: usize, span: Span) -> bool {
        let found = &self.loops[index];
        inside(found.span, span)
            && !inside(found.init, span)
            && self.homes.last() == found.home.as_ref()
    }

    fn member(&mut self, member: &StaticMemberExpression<'_>) {
        let Some((symbol, track)) = self.symbol_of(&member.object) else {
            return;
        };
        let name = member.property.name.as_str();
        let index = match track {
            Track::Object(index) | Track::Param(index) => index,
            Track::After(_) => return,
        };
        let shape = &self.loops[index].shape;
        let body_only = shape.bodies.iter().any(|prop| prop == name);
        let known = body_only || shape.heads.iter().any(|prop| prop == name);
        let placed = match track {
            Track::Object(_) => {
                self.at_home(index, member.span)
                    && (!body_only || inside(self.loops[index].body, member.span))
            }
            _ => true,
        };
        let fresh = !member.span.is_unspanned()
            && self
                .members
                .insert(member.span, (index, name.to_string()))
                .is_none();
        let count = self.count(symbol);
        count.classified += 1;
        count.bad |= member.optional || !known || !placed || !fresh;
    }

    fn mark_bad(&mut self, expression: &Expression<'_>) {
        if let Expression::StaticMemberExpression(member) = through_chain(expression) {
            if let Some((symbol, _)) = self.symbol_of(&member.object) {
                self.count(symbol).bad = true;
            }
        }
    }

    fn reset(&mut self, assign: &AssignmentExpression<'_>) {
        let AssignmentTarget::AssignmentTargetIdentifier(id) = &assign.left else {
            return;
        };
        let symbol = id
            .reference_id
            .get()
            .and_then(|reference| self.scoping.get_reference(reference).symbol_id());
        let Some((symbol, Track::Object(index))) =
            symbol.and_then(|symbol| self.tracked.get(&symbol).map(|track| (symbol, *track)))
        else {
            return;
        };
        let expected = self.loops[index].shape.reset == assign.span
            && assign.operator == AssignmentOperator::Assign;
        let count = self.count(symbol);
        count.classified += 1;
        count.bad |= !expected;
    }

    fn enter_loop(&mut self, it: &ForStatement<'_>) {
        let Some(shape) = candidate(it, self.scoping) else {
            return;
        };
        let index = self.loops.len();
        self.tracked.insert(shape.object, Track::Object(index));
        for symbol in &shape.after {
            self.tracked.insert(*symbol, Track::After(index));
        }
        let init = it.init.as_ref().map_or(it.span, GetSpan::span);
        let header_end = [
            it.init.as_ref().map(GetSpan::span),
            it.test.as_ref().map(GetSpan::span),
            it.update.as_ref().map(GetSpan::span),
        ]
        .into_iter()
        .flatten()
        .map(|span| span.end)
        .max()
        .unwrap_or(it.span.start);
        self.loops.push(LoopObject {
            shape,
            span: it.span,
            init,
            body: Span::new(header_end, it.span.end),
            home: self.homes.last().copied(),
            labeled: self.labeled.contains(&it.span),
        });
    }

    fn enter_call(&mut self, it: &CallExpression<'_>) {
        let Some((params, args)) = iife_of(it) else {
            return;
        };
        let mut loops = Vec::new();
        for arg in &args {
            match self.symbol_of(arg) {
                Some((_, Track::Object(index))) if !loops.contains(&index) => loops.push(index),
                _ => return,
            }
        }
        let placed = loops
            .iter()
            .all(|index| self.at_home(*index, it.span) && inside(self.loops[*index].body, it.span));
        if !placed || it.span.is_unspanned() {
            return;
        }
        for (param, index) in params.iter().zip(&loops) {
            self.tracked.insert(*param, Track::Param(*index));
        }
        for arg in &args {
            self.args.insert(arg.span());
        }
        self.iifes.push(Iife {
            span: it.span,
            loops,
            params,
        });
    }

    fn after_ref(&mut self, index: usize, symbol: SymbolId, span: Span) {
        let placed = self.at_home(index, span);
        let count = self.count(symbol);
        count.classified += 1;
        count.bad |= !placed;
    }
}

impl<'a> VisitJs<'a> for Gather<'_> {
    untwist_core::hooks!(
        visit_function,
        visit_arrow_function_expression,
        visit_class,
        visit_labeled_statement,
        visit_for_statement,
        visit_call_expression,
        visit_tagged_template_expression,
        visit_unary_expression,
        visit_expression,
        visit_assignment_expression,
        visit_simple_assignment_target,
        visit_identifier_reference,
    );

    fn visit_function(&mut self, it: &Function<'a>, flags: ScopeFlags) {
        self.homes.push(it.span);
        walk_js::walk_function(self, it, flags);
        self.homes.pop();
    }

    fn visit_arrow_function_expression(&mut self, it: &ArrowFunctionExpression<'a>) {
        self.homes.push(it.span);
        walk_js::walk_arrow_function_expression(self, it);
        self.homes.pop();
    }

    fn visit_class(&mut self, it: &Class<'a>) {
        self.homes.push(it.span);
        walk_js::walk_class(self, it);
        self.homes.pop();
    }

    fn visit_labeled_statement(&mut self, it: &LabeledStatement<'a>) {
        if let Statement::ForStatement(inner) = &it.body {
            self.labeled.insert(inner.span);
        }
        walk_js::walk_labeled_statement(self, it);
    }

    fn visit_for_statement(&mut self, it: &ForStatement<'a>) {
        self.enter_loop(it);
        walk_js::walk_for_statement(self, it);
    }

    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        self.mark_bad(&it.callee);
        self.enter_call(it);
        walk_js::walk_call_expression(self, it);
    }

    fn visit_tagged_template_expression(&mut self, it: &TaggedTemplateExpression<'a>) {
        self.mark_bad(&it.tag);
        walk_js::walk_tagged_template_expression(self, it);
    }

    fn visit_unary_expression(&mut self, it: &UnaryExpression<'a>) {
        if it.operator == UnaryOperator::Delete {
            self.mark_bad(&it.argument);
        }
        walk_js::walk_unary_expression(self, it);
    }

    fn visit_expression(&mut self, it: &Expression<'a>) {
        if let Expression::StaticMemberExpression(member) = it {
            self.member(member);
        }
        walk_js::walk_expression(self, it);
    }

    fn visit_assignment_expression(&mut self, it: &AssignmentExpression<'a>) {
        if let AssignmentTarget::AssignmentTargetIdentifier(_) = &it.left {
            self.reset(it);
        }
        walk_js::walk_assignment_expression(self, it);
    }

    fn visit_simple_assignment_target(&mut self, it: &SimpleAssignmentTarget<'a>) {
        if let SimpleAssignmentTarget::StaticMemberExpression(member) = it {
            self.member(member);
        }
        walk_js::walk_simple_assignment_target(self, it);
    }

    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        let symbol = it
            .reference_id
            .get()
            .and_then(|reference| self.scoping.get_reference(reference).symbol_id());
        let Some(symbol) = symbol else {
            return;
        };
        let Some(track) = self.tracked.get(&symbol).copied() else {
            return;
        };
        self.count(symbol).seen += 1;
        if self.args.contains(&it.span) {
            self.count(symbol).classified += 1;
        }
        if let Track::After(index) = track {
            self.after_ref(index, symbol, it.span);
        }
    }
}

fn settled(symbol: SymbolId, counts: &FxHashMap<SymbolId, Count>, scoping: &Scoping) -> bool {
    let total = scoping.get_resolved_reference_ids(symbol).len();
    let empty = Count::default();
    let count = counts.get(&symbol).unwrap_or(&empty);
    !count.bad
        && count.seen == total
        && count.classified == total
        && scoping.symbol_redeclarations(symbol).is_empty()
}

fn loop_ok(found: &LoopObject, counts: &FxHashMap<SymbolId, Count>, scoping: &Scoping) -> bool {
    let hoisted = found.shape.before > 0 && !found.shape.heads.is_empty();
    settled(found.shape.object, counts, scoping)
        && found
            .shape
            .after
            .iter()
            .all(|symbol| settled(*symbol, counts, scoping))
        && !(hoisted && found.labeled)
}

fn verdicts(gather: &Gather<'_>) -> Vec<bool> {
    let mut ok: Vec<bool> = gather
        .loops
        .iter()
        .map(|found| loop_ok(found, &gather.counts, gather.scoping))
        .collect();
    let iife_ok: Vec<bool> = gather
        .iifes
        .iter()
        .map(|iife| {
            iife.params
                .iter()
                .all(|param| settled(*param, &gather.counts, gather.scoping))
        })
        .collect();
    loop {
        let mut changed = false;
        for (at, iife) in gather.iifes.iter().enumerate() {
            let whole = iife_ok[at] && iife.loops.iter().all(|index| ok[*index]);
            if whole {
                continue;
            }
            for index in &iife.loops {
                changed |= std::mem::replace(&mut ok[*index], false);
            }
        }
        if !changed {
            return ok;
        }
    }
}

pub fn gather(program: &Program<'_>, scoping: &Scoping) -> Facts {
    let mut gather = Gather {
        scoping,
        homes: Vec::new(),
        labeled: FxHashSet::default(),
        tracked: FxHashMap::default(),
        counts: FxHashMap::default(),
        args: FxHashSet::default(),
        loops: Vec::new(),
        iifes: Vec::new(),
        members: FxHashMap::default(),
    };
    gather.visit_program(program);
    let ok = verdicts(&gather);
    Facts {
        loops: gather.loops,
        iifes: gather.iifes,
        members: gather.members,
        ok,
    }
}

impl Facts {
    pub fn kept(&self) -> usize {
        self.ok.iter().filter(|ok| !**ok).count()
    }

    pub fn iife_spans(&self) -> FxHashSet<Span> {
        self.iifes
            .iter()
            .filter(|iife| iife.loops.iter().all(|index| self.ok[*index]))
            .map(|iife| iife.span)
            .collect()
    }

    pub fn loop_at(&self, span: Span) -> Option<usize> {
        self.loops
            .iter()
            .position(|found| found.span == span)
            .filter(|index| self.ok[*index])
    }
}
