use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};
use untwist_core::semantic::is_shared_global;

use super::agen_roles::{self, InlineAsync, Wrapper};
use super::agen_shapes;
use super::gen_pieces::{self, Holder, Piece, Pieces};
use super::gen_probe::{constant, probe, reads_in, Probe};
use super::gen_register::definitions;
use super::gen_shapes::{
    Method, MethodShape, Name, Part, Prop, Shape, CONTEXT, ENGINE, FOR_IN, TOP,
};
use super::runtime::{Definition, Key, Role, Runtime};

pub struct Roles {
    pub inline: Option<InlineAsync>,
    pub wrapper: Option<Wrapper>,
    pub create: Option<SymbolId>,
    pub fixed: Option<(SymbolId, SymbolId)>,
    pub async_program: Option<SymbolId>,
    pub methods: FxHashMap<String, Method>,
    pub address: String,
    pub received: String,
    pub definitions: Vec<Definition>,
}

#[derive(Clone, Default)]
pub(super) struct Unifier {
    props: FxHashMap<Prop, String>,
    taken: FxHashMap<String, Prop>,
}

fn literals() -> FxHashSet<&'static str> {
    let tops = [TOP, agen_shapes::TOP]
        .into_iter()
        .flatten()
        .flat_map(|shape| shape.names.iter());
    let methods = [
        CONTEXT,
        ENGINE,
        FOR_IN,
        agen_shapes::WRAPPER_METHODS,
        agen_shapes::QUEUE_METHODS,
    ]
    .into_iter()
    .flatten()
    .flat_map(|shape| shape.names.iter().chain(std::iter::once(&shape.own)));
    tops.chain(methods)
        .filter_map(|name| match name {
            Name::L(text) => Some(*text),
            Name::P(_) => None,
        })
        .collect()
}

const OBJECT_MEMBERS: &[&str] = &[
    "constructor",
    "toString",
    "toLocaleString",
    "valueOf",
    "hasOwnProperty",
    "isPrototypeOf",
    "propertyIsEnumerable",
    "__proto__",
    "__defineGetter__",
    "__defineSetter__",
    "__lookupGetter__",
    "__lookupSetter__",
];

pub(super) fn inherited(name: &str) -> bool {
    OBJECT_MEMBERS.contains(&name)
}

impl Unifier {
    fn bind(&mut self, prop: Prop, actual: &str, literals: &FxHashSet<&str>) -> bool {
        if let Some(bound) = self.props.get(&prop) {
            return bound == actual;
        }
        if literals.contains(actual) || self.taken.contains_key(actual) || inherited(actual) {
            return false;
        }
        self.props.insert(prop, actual.to_string());
        self.taken.insert(actual.to_string(), prop);
        true
    }

    fn name(&mut self, expected: Name, actual: &str, literals: &FxHashSet<&str>) -> bool {
        match expected {
            Name::L(text) => text == actual,
            Name::P(prop) => self.bind(prop, actual, literals),
        }
    }

    pub(super) fn fits(
        &self,
        expected: &[Name],
        actual: &[String],
        literals: &FxHashSet<&str>,
    ) -> Option<Self> {
        if expected.len() != actual.len() {
            return None;
        }
        let mut trial = self.clone();
        expected
            .iter()
            .zip(actual)
            .all(|(expected, actual)| trial.name(*expected, actual, literals))
            .then_some(trial)
    }
}

pub struct Finder<'p, 'r, 's> {
    pub pieces: &'p Pieces,
    pub(super) runtime: &'r Runtime,
    pub(super) scoping: &'s Scoping,
    pub program: &'p Program<'p>,
    pub(super) literals: FxHashSet<&'static str>,
    pub(super) unifier: Unifier,
    pub(super) parts: FxHashMap<Part, SymbolId>,
    caller: Option<SymbolId>,
    pub verified: Vec<&'p Piece>,
    pub probe: Option<Probe>,
}

impl<'p> Finder<'p, '_, '_> {
    fn external_fits(&self, symbol: SymbolId, part: Part) -> bool {
        match part {
            Part::Caller => self.scoping.symbol_flags(symbol).is_function(),
            Part::SetProto => self.probe.is_some_and(|probe| probe.alias == symbol),
            Part::MakeIterator => self
                .runtime
                .usable(Role::MakeIterator)
                .is_some_and(|key| *key == Key::Symbol(symbol)),
            other => self.parts.get(&other) == Some(&symbol),
        }
    }

    pub(super) fn externals_fit(&self, piece: &Piece, expected: &[Part]) -> bool {
        let found: Vec<SymbolId> = piece
            .print
            .external
            .iter()
            .map(|(symbol, _)| symbol)
            .collect();
        found.len() == expected.len()
            && found
                .iter()
                .zip(expected)
                .all(|(symbol, part)| self.external_fits(*symbol, *part))
    }

    fn caller_of(piece: &Piece, expected: &[Part]) -> Option<SymbolId> {
        let index = expected.iter().position(|part| *part == Part::Caller)?;
        piece
            .print
            .external
            .iter()
            .nth(index)
            .map(|(symbol, _)| symbol)
    }

    fn top(&mut self, shape: &Shape) {
        let mut found: Vec<(&'p Piece, SymbolId, Unifier)> = Vec::new();
        for piece in &self.pieces.pieces {
            let Holder::Top(symbol) = piece.holder else {
                continue;
            };
            let fits = piece.print.hash == shape.hash
                && piece.print.own_writes == 0
                && constant(symbol, self.scoping)
                && self.externals_fit(piece, shape.external);
            if let Some(unifier) = fits
                .then(|| self.unifier.fits(shape.names, &piece.names, &self.literals))
                .flatten()
            {
                found.push((piece, symbol, unifier));
            }
        }
        let (Some((piece, symbol, unifier)), true) = (found.pop(), found.is_empty()) else {
            return;
        };
        if shape.part == Part::CreateFixed {
            self.caller = Self::caller_of(piece, shape.external);
        }
        self.unifier = unifier;
        self.parts.insert(shape.part, symbol);
        self.verified.push(piece);
    }

    fn method(&mut self, piece: &'p Piece, name: &str, shapes: &[MethodShape]) -> Option<Method> {
        let mut found: Vec<(Method, Unifier)> = Vec::new();
        for shape in shapes {
            if piece.print.hash != shape.hash || !self.externals_fit(piece, shape.external) {
                continue;
            }
            let Some(mut unifier) = self.unifier.fits(shape.names, &piece.names, &self.literals)
            else {
                continue;
            };
            if unifier.name(shape.own, name, &self.literals) {
                found.push((shape.method, unifier));
            }
        }
        let (Some((method, unifier)), true) = (found.pop(), found.is_empty()) else {
            return None;
        };
        self.unifier = unifier;
        self.verified.push(piece);
        Some(method)
    }

    pub(super) fn members(&mut self, owner: SymbolId, shapes: &[MethodShape]) -> Option<Members> {
        let mut events: Vec<(usize, Event<'p>)> = Vec::new();
        for piece in &self.pieces.pieces {
            if let Holder::Member(holder, name) = &piece.holder {
                if *holder == owner {
                    events.push((piece.at, Event::Piece(piece, name)));
                }
            }
        }
        for alias in &self.pieces.aliases {
            if alias.owner == owner {
                events.push((alias.at, Event::Alias(&alias.name, &alias.from)));
            }
        }
        events.sort_by_key(|(at, _)| *at);
        let mut members = Members {
            owner,
            map: FxHashMap::default(),
            statements: Vec::new(),
        };
        for (at, event) in events {
            match event {
                Event::Piece(piece, name) => {
                    let method = self.method(piece, name, shapes)?;
                    members.map.insert(name.clone(), Some(method));
                    members.statements.push((at, 1));
                }
                Event::Alias(name, from) => {
                    let method = members.map.get(from).copied().flatten()?;
                    members.map.insert(name.clone(), Some(method));
                    members.statements.push((at, 2));
                }
            }
        }
        Some(members)
    }

    pub(super) fn referenced_only_here(
        &self,
        owner: SymbolId,
        members: &Members,
        extra: usize,
    ) -> bool {
        let mut allowed = extra;
        for (at, structural) in &members.statements {
            let Some(statement) = self.program.body.get(*at) else {
                return false;
            };
            if reads_in(statement, owner, self.scoping) != *structural {
                return false;
            }
            allowed += structural;
        }
        for piece in &self.verified {
            allowed += piece
                .print
                .external
                .iter()
                .filter(|(symbol, _)| *symbol == owner)
                .map(|(_, count)| count as usize)
                .sum::<usize>();
        }
        self.scoping.get_resolved_references(owner).count() == allowed
    }

    pub(super) fn prop(&self, prop: Prop) -> Option<&str> {
        self.unifier.props.get(&prop).map(String::as_str)
    }

    pub(super) fn method_is(&self, members: &Members, name: Option<&str>, method: Method) -> bool {
        name.and_then(|name| members.map.get(name).copied().flatten()) == Some(method)
    }

    pub(super) fn fields_free(&self, members: &Members, fields: &[Prop]) -> bool {
        fields.iter().all(|field| {
            self.prop(*field)
                .is_some_and(|name| !members.map.contains_key(name))
        })
    }
}

enum Event<'p> {
    Piece(&'p Piece, &'p String),
    Alias(&'p String, &'p String),
}

pub struct Members {
    pub owner: SymbolId,
    map: FxHashMap<String, Option<Method>>,
    pub statements: Vec<(usize, usize)>,
}

impl Members {
    pub fn empty(owner: SymbolId) -> Self {
        Members {
            owner,
            map: FxHashMap::default(),
            statements: Vec::new(),
        }
    }
}

const CONTEXT_FIELDS: &[Prop] = &[
    Prop::Running,
    Prop::Delegate,
    Prop::Received,
    Prop::Address,
    Prop::Finally,
    Prop::Catch,
    Prop::Contexts,
    Prop::Abrupt,
];

const ENGINE_PARTS: &[Part] = &[
    Part::Context,
    Part::Start,
    Part::CheckResult,
    Part::NextStep,
    Part::YieldAllStep,
    Part::Engine,
    Part::EngineReturn,
    Part::Generator,
];

fn owner_checked(
    finder: &mut Finder<'_, '_, '_>,
    part: Part,
    shapes: &[MethodShape],
) -> Option<Members> {
    let owner = *finder.parts.get(&part)?;
    finder.members(owner, shapes)
}

fn engine_sound(finder: &Finder<'_, '_, '_>, context: &Members, engine: &Members) -> bool {
    let next = finder.prop(Prop::Next);
    let throw = finder.prop(Prop::Throw);
    finder.method_is(context, next, Method::Next)
        && finder.method_is(context, throw, Method::Throw)
        && finder.method_is(context, Some("return"), Method::Return)
        && finder.method_is(context, Some("yield"), Method::Yield)
        && finder.method_is(engine, next, Method::Next)
        && finder.method_is(engine, throw, Method::Throw)
        && finder.fields_free(context, CONTEXT_FIELDS)
        && finder.fields_free(engine, &[Prop::Context, Prop::Program])
        && ENGINE_PARTS
            .iter()
            .all(|part| finder.parts.contains_key(part))
}

fn owners_sound(
    finder: &Finder<'_, '_, '_>,
    context: &Members,
    engine: &Members,
    for_in: Option<&Members>,
    inlined: usize,
) -> bool {
    let owned = |part: Part, members: &Members, extra: usize| {
        finder
            .parts
            .get(&part)
            .is_some_and(|owner| finder.referenced_only_here(*owner, members, extra))
    };
    owned(Part::Context, context, 0)
        && owned(Part::Engine, engine, inlined)
        && for_in.is_none_or(|members| owned(Part::ForInIter, members, 0))
}

fn inline_async(finder: &Finder<'_, '_, '_>) -> Option<InlineAsync> {
    Some(InlineAsync {
        driver: *finder.parts.get(&Part::Driver)?,
        generator: *finder.parts.get(&Part::Generator)?,
        engine: *finder.parts.get(&Part::Engine)?,
    })
}

fn usable(method: Method) -> bool {
    !matches!(
        method,
        Method::Next | Method::Throw | Method::JumpThrough | Method::ForIn | Method::GetNext
    )
}

fn named_elsewhere(finder: &Finder<'_, '_, '_>) -> bool {
    let tops = finder.verified.iter().map(|piece| match piece.holder {
        Holder::Top(symbol) => symbol,
        Holder::Member(owner, _) => owner,
    });
    tops.chain(finder.parts.values().copied())
        .any(|symbol| is_shared_global(finder.scoping.symbol_name(symbol)))
}

pub fn identify(program: &Program<'_>, runtime: &Runtime, scoping: &Scoping) -> Option<Roles> {
    let pieces = gen_pieces::collect(program, runtime.opaque_at, scoping);
    let mut finder = Finder {
        pieces: &pieces,
        runtime,
        scoping,
        program,
        literals: literals(),
        unifier: Unifier::default(),
        parts: FxHashMap::default(),
        caller: None,
        verified: Vec::new(),
        probe: probe(&pieces, program, runtime, scoping),
    };
    for shape in TOP {
        finder.top(shape);
    }
    let for_in = match finder.parts.contains_key(&Part::ForInIter) {
        true => Some(owner_checked(&mut finder, Part::ForInIter, FOR_IN)?),
        false => None,
    };
    let context = owner_checked(&mut finder, Part::Context, CONTEXT)?;
    let engine = owner_checked(&mut finder, Part::Engine, ENGINE)?;
    let inline = inline_async(&finder);
    let mut owners: Vec<&Members> = vec![&context, &engine];
    owners.extend(for_in.as_ref());
    let skip = agen_roles::statement_indices(&finder, &owners);
    let inlined = agen_roles::outside(&finder, inline, &[], &[], &skip).inlined;
    if !engine_sound(&finder, &context, &engine)
        || !owners_sound(&finder, &context, &engine, for_in.as_ref(), inlined)
    {
        return None;
    }
    let found = agen_roles::wrapper(&mut finder, &owners, inline);
    if named_elsewhere(&finder) {
        return None;
    }
    let methods = context
        .map
        .iter()
        .filter_map(|(name, method)| {
            method
                .filter(|method| usable(*method))
                .map(|method| (name.clone(), method))
        })
        .collect();
    let fixed = finder
        .parts
        .get(&Part::CreateFixed)
        .copied()
        .zip(finder.caller);
    let mut registered: Vec<&Members> = vec![&context, &engine];
    registered.extend(found.iter().flat_map(|found| found.members.iter()));
    let definitions = definitions(&finder, &registered, for_in.as_ref());
    Some(Roles {
        definitions,
        inline: inline.filter(|_| inlined > 0),
        wrapper: found.as_ref().map(|found| found.wrapper),
        create: finder.parts.get(&Part::Create).copied(),
        fixed,
        async_program: finder.parts.get(&Part::AsyncProgram).copied(),
        methods,
        address: finder.prop(Prop::Address)?.to_string(),
        received: finder.prop(Prop::Received)?.to_string(),
    })
}
