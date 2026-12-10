use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};
use untwist_core::visit_js::{walk_js, VisitJs};

use super::agen_shapes::{
    self, MAKE_ASYNC, QUEUE, QUEUE_FIELDS, QUEUE_METHODS, RECORD, TOP, WRAPPER, WRAPPER_FIELDS,
    WRAPPER_METHODS,
};
use super::gen_pieces::{Holder, Piece};
use super::gen_probe::constant;
use super::gen_roles::{Finder, Members, Unifier};
use super::gen_shapes::{Method, MethodShape, Part, Shape};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wrapper {
    pub wrapper: SymbolId,
    pub record: SymbolId,
    pub make: SymbolId,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InlineAsync {
    pub driver: SymbolId,
    pub generator: SymbolId,
    pub engine: SymbolId,
}

fn ident_symbol(expression: &Expression<'_>, scoping: &Scoping) -> Option<SymbolId> {
    let Expression::Identifier(id) = expression.without_parentheses() else {
        return None;
    };
    scoping.get_reference(id.reference_id.get()?).symbol_id()
}

fn sole_argument<'k, 'a>(arguments: &'k [Argument<'a>]) -> Option<&'k Expression<'a>> {
    match arguments {
        [only] => only.as_expression().map(Expression::without_parentheses),
        _ => None,
    }
}

fn constructed<'k, 'a>(
    expression: &'k Expression<'a>,
    symbol: SymbolId,
    scoping: &Scoping,
) -> Option<&'k Expression<'a>> {
    let Expression::NewExpression(made) = expression.without_parentheses() else {
        return None;
    };
    (ident_symbol(&made.callee, scoping) == Some(symbol))
        .then(|| sole_argument(&made.arguments))
        .flatten()
}

impl InlineAsync {
    pub fn program<'k, 'a>(
        &self,
        call: &'k CallExpression<'a>,
        scoping: &Scoping,
    ) -> Option<&'k Expression<'a>> {
        if call.optional || ident_symbol(&call.callee, scoping) != Some(self.driver) {
            return None;
        }
        let generator = constructed(sole_argument(&call.arguments)?, self.generator, scoping)?;
        let program = constructed(generator, self.engine, scoping)?;
        matches!(program, Expression::FunctionExpression(_)).then_some(program)
    }
}

struct Sites<'s> {
    inline: Option<InlineAsync>,
    news: FxHashSet<SymbolId>,
    calls: FxHashSet<SymbolId>,
    scoping: &'s Scoping,
    skip: &'s FxHashSet<usize>,
    inlined: usize,
    callees: FxHashMap<SymbolId, usize>,
}

impl Sites<'_> {
    fn callee(&mut self, callee: &Expression<'_>, constructs: bool) {
        let Expression::Identifier(id) = callee else {
            return;
        };
        let Some(symbol) = id
            .reference_id
            .get()
            .and_then(|reference| self.scoping.get_reference(reference).symbol_id())
        else {
            return;
        };
        let set = if constructs { &self.news } else { &self.calls };
        if set.contains(&symbol) {
            *self.callees.entry(symbol).or_default() += 1;
        }
    }
}

impl<'a> VisitJs<'a> for Sites<'_> {
    untwist_core::hooks!(visit_call_expression, visit_new_expression);

    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        if let Some(inline) = self.inline {
            if inline.program(it, self.scoping).is_some() {
                self.inlined += 1;
            }
        }
        if !it.optional {
            self.callee(&it.callee, false);
        }
        walk_js::walk_call_expression(self, it);
    }

    fn visit_new_expression(&mut self, it: &NewExpression<'a>) {
        self.callee(&it.callee, true);
        walk_js::walk_new_expression(self, it);
    }
}

pub struct Outside {
    pub inlined: usize,
    callees: FxHashMap<SymbolId, usize>,
}

impl Outside {
    pub fn callees(&self, symbol: SymbolId) -> usize {
        self.callees.get(&symbol).copied().unwrap_or(0)
    }
}

pub fn outside(
    finder: &Finder<'_, '_, '_>,
    inline: Option<InlineAsync>,
    news: &[SymbolId],
    calls: &[SymbolId],
    skip: &FxHashSet<usize>,
) -> Outside {
    let mut sites = Sites {
        inline,
        news: news.iter().copied().collect(),
        calls: calls.iter().copied().collect(),
        scoping: finder.scoping,
        skip,
        inlined: 0,
        callees: FxHashMap::default(),
    };
    for (at, statement) in finder.program.body.iter().enumerate() {
        if !sites.skip.contains(&at) {
            sites.visit_statement(statement);
        }
    }
    Outside {
        inlined: sites.inlined,
        callees: sites.callees,
    }
}

fn shape_of(part: Part) -> Option<&'static Shape> {
    TOP.iter().find(|shape| shape.part == part)
}

fn sole_top<'p>(finder: &Finder<'p, '_, '_>, symbol: SymbolId) -> Option<&'p Piece> {
    let mut found = finder
        .pieces
        .pieces
        .iter()
        .filter(|piece| piece.holder == Holder::Top(symbol));
    let piece = found.next()?;
    found.next().is_none().then_some(piece)
}

fn member_shape<'m>(
    piece: &Piece,
    name: &str,
    shapes: &'m [MethodShape],
) -> Option<&'m MethodShape> {
    shapes.iter().find(|shape| {
        shape.hash == piece.print.hash
            && matches!(shape.own, super::gen_shapes::Name::L(own) if own == name)
    })
}

struct Assign {
    parts: FxHashMap<Part, SymbolId>,
    queue: Vec<Part>,
}

impl Assign {
    fn link(&mut self, piece: &Piece, expected: &[Part]) -> Option<()> {
        (piece.print.external.iter().count() == expected.len()).then_some(())?;
        for ((symbol, _), part) in piece.print.external.iter().zip(expected) {
            if *part == Part::MakeIterator {
                continue;
            }
            match self.parts.get(part) {
                Some(bound) => (*bound == symbol).then_some(())?,
                None => {
                    self.parts.insert(*part, symbol);
                    self.queue.push(*part);
                }
            }
        }
        Some(())
    }
}

fn methods_of(part: Part) -> &'static [MethodShape] {
    if part == WRAPPER {
        WRAPPER_METHODS
    } else if part == QUEUE {
        QUEUE_METHODS
    } else {
        &[]
    }
}

fn anchor(finder: &Finder<'_, '_, '_>) -> Option<SymbolId> {
    let shape = shape_of(WRAPPER)?;
    let mut found = finder.pieces.pieces.iter().filter_map(|piece| {
        let Holder::Top(symbol) = piece.holder else {
            return None;
        };
        (piece.print.hash == shape.hash
            && Unifier::default()
                .fits(shape.names, &piece.names, &finder.literals)
                .is_some())
        .then_some(symbol)
    });
    let symbol = found.next()?;
    found.next().is_none().then_some(symbol)
}

fn assign(finder: &Finder<'_, '_, '_>) -> Option<FxHashMap<Part, SymbolId>> {
    let mut assign = Assign {
        parts: FxHashMap::default(),
        queue: vec![WRAPPER],
    };
    assign.parts.insert(WRAPPER, anchor(finder)?);
    while let Some(part) = assign.queue.pop() {
        let symbol = *assign.parts.get(&part)?;
        let shape = shape_of(part)?;
        let piece = sole_top(finder, symbol)?;
        (piece.print.hash == shape.hash).then_some(())?;
        assign.link(piece, shape.external)?;
        let shapes = methods_of(part);
        for piece in &finder.pieces.pieces {
            let Holder::Member(owner, name) = &piece.holder else {
                continue;
            };
            if *owner == symbol {
                let method = member_shape(piece, name, shapes)?;
                assign.link(piece, method.external)?;
            }
        }
    }
    (assign.parts.len() == TOP.len()).then_some(assign.parts)
}

fn verify_top(finder: &mut Finder<'_, '_, '_>, shape: &Shape) -> Option<()> {
    let symbol = *finder.parts.get(&shape.part)?;
    let piece = sole_top(finder, symbol)?;
    let fits = piece.print.hash == shape.hash
        && piece.print.own_writes == 0
        && constant(symbol, finder.scoping)
        && finder.externals_fit(piece, shape.external);
    fits.then_some(())?;
    finder.unifier = finder
        .unifier
        .fits(shape.names, &piece.names, &finder.literals)?;
    finder.verified.push(piece);
    Some(())
}

fn all_methods(finder: &Finder<'_, '_, '_>, members: &Members, shapes: &[MethodShape]) -> bool {
    shapes.iter().all(|shape| match shape.method {
        Method::Named(name) => finder.method_is(members, Some(name), shape.method),
        _ => false,
    })
}

pub fn statement_indices(finder: &Finder<'_, '_, '_>, owners: &[&Members]) -> FxHashSet<usize> {
    finder
        .verified
        .iter()
        .map(|piece| piece.at)
        .chain(
            owners
                .iter()
                .flat_map(|members| members.statements.iter().map(|(at, _)| *at)),
        )
        .collect()
}

pub struct Found {
    pub wrapper: Wrapper,
    pub members: Vec<Members>,
}

fn verified_wrapper(finder: &mut Finder<'_, '_, '_>) -> Option<(Members, Members)> {
    let parts = assign(finder)?;
    for (part, symbol) in parts {
        finder.parts.insert(part, symbol);
    }
    for shape in TOP {
        verify_top(finder, shape)?;
    }
    let wrapper = finder.members(*finder.parts.get(&WRAPPER)?, WRAPPER_METHODS)?;
    let queue = finder.members(*finder.parts.get(&QUEUE)?, QUEUE_METHODS)?;
    let sound = all_methods(finder, &wrapper, WRAPPER_METHODS)
        && all_methods(finder, &queue, QUEUE_METHODS)
        && finder.fields_free(&wrapper, WRAPPER_FIELDS)
        && finder.fields_free(&queue, QUEUE_FIELDS);
    sound.then_some((wrapper, queue))
}

fn owned_only(
    finder: &Finder<'_, '_, '_>,
    members: &[&Members],
    outside: &Outside,
    no_members: &Members,
) -> bool {
    agen_shapes::TOP.iter().all(|shape| {
        let Some(symbol) = finder.parts.get(&shape.part).copied() else {
            return false;
        };
        let own = members
            .iter()
            .find(|members| members.owner == symbol)
            .copied()
            .unwrap_or(no_members);
        finder.referenced_only_here(symbol, own, outside.callees(symbol))
    })
}

pub fn wrapper(
    finder: &mut Finder<'_, '_, '_>,
    owners: &[&Members],
    inline: Option<InlineAsync>,
) -> Option<Found> {
    let saved = std::mem::take(&mut finder.unifier);
    let verified = finder.verified.len();
    let found = verified_wrapper(finder);
    finder.unifier = saved;
    let Some((wrapper, queue)) = found else {
        finder.verified.truncate(verified);
        return None;
    };
    let record = *finder.parts.get(&RECORD)?;
    let make = *finder.parts.get(&MAKE_ASYNC)?;
    let symbol = wrapper.owner;
    let mut all: Vec<&Members> = owners.to_vec();
    all.extend([&wrapper, &queue]);
    let skip = statement_indices(finder, &all);
    let outside = outside(finder, inline, &[symbol, record], &[make], &skip);
    let empty = Members::empty(symbol);
    if !owned_only(finder, &[&wrapper, &queue], &outside, &empty) {
        finder.verified.truncate(verified);
        return None;
    }
    Some(Found {
        wrapper: Wrapper {
            wrapper: symbol,
            record,
            make,
        },
        members: vec![wrapper, queue],
    })
}
