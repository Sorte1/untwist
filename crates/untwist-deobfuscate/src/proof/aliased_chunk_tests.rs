use oxc_allocator::Allocator;
use oxc_parser::Parser;
use oxc_semantic::SemanticBuilder;
use oxc_span::SourceType;
use rustc_hash::FxHashMap;
use untwist_core::budget::{self, Hit, Limits};

use super::aliased::BuiltinAliases;
use super::aliased_flows::builtin_aliases_in_chunks;
use super::aliased_solve::SOLVE_CHUNK;

fn sorted<T: std::fmt::Debug>(items: impl Iterator<Item = T>) -> Vec<String> {
    let mut items: Vec<String> = items.map(|item| format!("{item:?}")).collect();
    items.sort();
    items
}

fn fingerprint(aliases: &BuiltinAliases<'_>) -> String {
    let objects = aliases
        .string_objects
        .iter()
        .map(|(symbol, keys)| (symbol, sorted(keys.iter())));
    format!(
        "{:?} {:?} {} {} {} {:?} {:?} {:?} {:?}",
        sorted(aliases.values.iter()),
        sorted(aliases.returns.iter()),
        aliases.this_bits,
        aliases.lost,
        aliases.function_methods_written,
        sorted(aliases.strings.iter()),
        sorted(aliases.unknown_strings.iter()),
        sorted(aliases.string_arrays.iter()),
        sorted(objects),
    )
}

fn solved(source: &str, chunk: usize) -> String {
    let alloc = Allocator::default();
    let parsed = Parser::new(&alloc, source, SourceType::cjs()).parse();
    let scoping = SemanticBuilder::new()
        .build(&parsed.program)
        .semantic
        .into_scoping();
    fingerprint(&builtin_aliases_in_chunks(
        &parsed.program,
        &scoping,
        FxHashMap::default(),
        chunk,
    ))
}

fn chain(count: usize) -> String {
    let mut source =
        String::from("var t = ['constructor'], o = {k: 'call'}; var a0 = Object; var s0 = t[0];\n");
    for at in 1..count {
        source.push_str(&format!(
            "var a{at} = a{}; var s{at} = s{} + o.k; function f{at}(p) {{ return p; }} f{at}(a{at});\n",
            at - 1,
            at - 1
        ));
    }
    source.push_str("a0 = Function; this.x = a0; Object.defineProperty(a1, 'k', {});\n");
    source
}

fn assert_chunk_free(source: &str) {
    let whole = solved(source, usize::MAX);
    for chunk in [1, 2, 3, SOLVE_CHUNK - 1, SOLVE_CHUNK, SOLVE_CHUNK + 1] {
        assert_eq!(solved(source, chunk), whole, "chunk {chunk}");
    }
}

#[test]
fn work_around_the_chunk_size_solves_the_same() {
    for count in [
        0,
        1,
        2,
        SOLVE_CHUNK / 4,
        SOLVE_CHUNK - 1,
        SOLVE_CHUNK,
        SOLVE_CHUNK + 1,
    ] {
        assert_chunk_free(&chain(count));
    }
}

#[test]
fn a_spent_budget_gives_up_at_the_same_item_in_any_chunk_size() {
    let source = chain(1200);
    let fresh = solved(&source, usize::MAX);
    let _scope = budget::enter(Limits::default());
    budget::trip(Hit::Time);
    let spent = solved(&source, usize::MAX);
    assert_ne!(spent, fresh);
    assert_chunk_free(&source);
}
