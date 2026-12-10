use oxc_span::GetSpan;
use oxc_syntax::symbol::SymbolId;

use super::gen_pieces::{Holder, Piece};
use super::gen_roles::{Finder, Members};
use super::runtime::{Definition, Key, Trust};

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

fn member_key(at: usize) -> Key {
    Key::Path(format!("#{at}"))
}

fn externals(piece: &Piece) -> Vec<Key> {
    piece
        .print
        .external
        .iter()
        .map(|(symbol, _)| Key::Symbol(symbol))
        .collect()
}

fn member_definitions(finder: &Finder<'_, '_, '_>, members: &Members, out: &mut Vec<Definition>) {
    for (at, _) in &members.statements {
        let Some(statement) = finder.program.body.get(*at) else {
            continue;
        };
        let deps = finder
            .pieces
            .pieces
            .iter()
            .find(|piece| {
                piece.at == *at
                    && matches!(&piece.holder, Holder::Member(owner, _) if *owner == members.owner)
            })
            .map(externals)
            .unwrap_or_default();
        out.push(definition(member_key(*at), *at, statement.span(), deps));
    }
}

fn owner_deps(members: &[&Members], symbol: SymbolId) -> Vec<Key> {
    members
        .iter()
        .filter(|members| members.owner == symbol)
        .flat_map(|members| members.statements.iter().map(|(at, _)| member_key(*at)))
        .collect()
}

fn probe_definitions(finder: &Finder<'_, '_, '_>, out: &mut Vec<Definition>) {
    let Some(probe) = finder.probe else {
        return;
    };
    let Some(statement) = finder.program.body.get(probe.at) else {
        return;
    };
    let probe_key = member_key(probe.at);
    let span = statement.span();
    out.push(definition(probe_key.clone(), probe.at, span, Vec::new()));
    out.push(definition(
        Key::Symbol(probe.source),
        probe.at,
        span,
        vec![probe_key],
    ));
    out.push(definition(
        Key::Symbol(probe.alias),
        probe.at,
        span,
        vec![Key::Symbol(probe.source)],
    ));
}

pub fn definitions(
    finder: &Finder<'_, '_, '_>,
    owners: &[&Members],
    for_in: Option<&Members>,
) -> Vec<Definition> {
    let mut all: Vec<&Members> = owners.to_vec();
    all.extend(for_in);
    let mut out = Vec::new();
    for piece in &finder.verified {
        let Holder::Top(symbol) = piece.holder else {
            continue;
        };
        let Some(statement) = finder.program.body.get(piece.at) else {
            continue;
        };
        let mut deps = externals(piece);
        deps.extend(owner_deps(&all, symbol));
        out.push(definition(
            Key::Symbol(symbol),
            piece.at,
            statement.span(),
            deps,
        ));
    }
    for members in &all {
        member_definitions(finder, members, &mut out);
    }
    probe_definitions(finder, &mut out);
    out
}
