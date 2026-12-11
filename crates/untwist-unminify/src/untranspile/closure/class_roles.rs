use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_span::GetSpan;
use oxc_syntax::symbol::SymbolId;

use untwist_core::semantic::is_shared_global;

use super::gen_pieces::{self, Holder, Piece};
use super::gen_probe::{constant, probe_of, Probe};
use super::gen_roles::inherited;
use super::runtime::{Definition, Key, Role, Runtime, Trust};

const INHERITS: u128 = 0x290d76c7de40e471b3b423de4d0a4c5d;
const OBJECT_CREATE: u128 = 0x8fd10f438bbb30ffe860b415e78a7203;
const INHERITS_NAMES: [&str; 5] = [
    "prototype",
    "constructor",
    "defineProperties",
    "getOwnPropertyDescriptor",
    "defineProperty",
];

pub struct ClassRoles {
    pub super_name: String,
    pub definitions: Vec<Definition>,
}

fn super_name(names: &[String]) -> Option<&str> {
    let (last, fixed) = names.split_last()?;
    let fits = fixed.len() == INHERITS_NAMES.len()
        && fixed
            .iter()
            .zip(INHERITS_NAMES)
            .all(|(found, want)| found == want)
        && !INHERITS_NAMES.contains(&last.as_str())
        && !inherited(last);
    fits.then_some(last.as_str())
}

fn creates(symbol: SymbolId, runtime: &Runtime) -> bool {
    let key = Key::Symbol(symbol);
    runtime.ready(&key).is_some()
        && runtime
            .find(&key)
            .is_some_and(|at| runtime.definitions[at].hash == OBJECT_CREATE)
}

fn inherits_piece<'p>(
    pieces: &'p [Piece],
    runtime: &Runtime,
    scoping: &Scoping,
) -> Option<(&'p Piece, SymbolId, SymbolId)> {
    let mut found = pieces.iter().filter_map(|piece| {
        let Holder::Top(symbol) = piece.holder else {
            return None;
        };
        let external: Vec<SymbolId> = piece.print.external.iter().map(|(s, _)| s).collect();
        let [create, set_proto] = external.as_slice() else {
            return None;
        };
        let fits = piece.print.hash == INHERITS
            && piece.print.own_writes == 0
            && constant(symbol, scoping)
            && super_name(&piece.names).is_some()
            && creates(*create, runtime);
        fits.then_some((piece, symbol, *set_proto))
    });
    let first = found.next()?;
    found.next().is_none().then_some(first)
}

fn definition(key: Key, at: usize, span: oxc_span::Span, deps: Vec<Key>) -> Definition {
    Definition {
        key,
        at,
        span,
        eager: false,
        hoisted: false,
        known: true,
        recognised: true,
        deps,
        role: None,
        trust: Trust::Ready(at),
        hash: 0,
    }
}

fn probe_definitions(probe: Probe, program: &Program<'_>) -> Option<Vec<Definition>> {
    let span = program.body.get(probe.at)?.span();
    let probe_key = Key::Path(format!("#{}", probe.at));
    Some(vec![
        definition(probe_key.clone(), probe.at, span, Vec::new()),
        definition(Key::Symbol(probe.source), probe.at, span, vec![probe_key]),
        definition(
            Key::Symbol(probe.alias),
            probe.at,
            span,
            vec![Key::Symbol(probe.source)],
        ),
    ])
}

pub fn identify(program: &Program<'_>, runtime: &Runtime, scoping: &Scoping) -> Option<ClassRoles> {
    if runtime.namespace.is_some() || runtime.role(Role::Inherits).is_some() {
        return None;
    }
    let pieces = gen_pieces::collect(program, runtime.opaque_at, scoping);
    let (piece, symbol, set_proto) = inherits_piece(&pieces.pieces, runtime, scoping)?;
    let probe = probe_of(set_proto, program, runtime, scoping)?;
    let named = [symbol, probe.alias, probe.source]
        .iter()
        .any(|symbol| is_shared_global(scoping.symbol_name(*symbol)));
    if named {
        return None;
    }
    let span = program.body.get(piece.at)?.span();
    let create = piece.print.external.iter().map(|(s, _)| Key::Symbol(s));
    let mut inherits = definition(Key::Symbol(symbol), piece.at, span, create.collect());
    inherits.role = Some(Role::Inherits);
    let mut definitions = probe_definitions(probe, program)?;
    definitions.push(inherits);
    Some(ClassRoles {
        super_name: super_name(&piece.names)?.to_string(),
        definitions,
    })
}
