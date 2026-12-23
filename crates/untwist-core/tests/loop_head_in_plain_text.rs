use oxc_allocator::Allocator;
use untwist_core::parse::parse_program;
use untwist_core::semantic::{build_scoping, never_rebound};

#[test]
fn the_first_valued_loop_head_of_a_process_is_seen_by_the_plain_parser() {
    let alloc = Allocator::default();
    let parsed = parse_program(
        &alloc,
        "function f(o) { for (var k = 1 in o); return k; } var kept = 1;",
    );
    let scoping = build_scoping(&parsed.program).scoping;
    let named = |name: &str| {
        scoping
            .symbol_ids()
            .find(|symbol| scoping.symbol_name(*symbol) == name)
            .expect("the binding")
    };
    assert!(!never_rebound(&scoping, named("k")));
    assert!(never_rebound(&scoping, named("kept")));
}
