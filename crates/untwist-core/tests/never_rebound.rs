use oxc_allocator::Allocator;
use untwist_core::parse::parse_named_script;
use untwist_core::semantic::{build_scoping, is_constant_binding, never_rebound};

const REBOUND: [&str; 12] = [
    "var k = 1; k = 2;",
    "for (var k = 1 in o);",
    "a: for (var k = 1 in o) for (var k = 2 in o);",
    "var k = 1; for (var k in o);",
    "var k = 1; for (var k of o);",
    "var k = 1; for (var [k] of o);",
    "var k = 1; var [k] = o;",
    "var k = 1; var { a: { k = 2 } } = o;",
    "var k = 1; var { ...k } = o;",
    "var k = 1; try {} catch (e) { var k = e; }",
    "var k = 1; var k = 2;",
    "var k = 1; { function k() {} }",
];

const FIXED: [&str; 4] = [
    "var k = 1;",
    "const k = 1; for (const j in o);",
    "function k() {}",
    "var k = 1; { let k = 2; }",
];

fn fixed(body: &str) -> [bool; 2] {
    let source = format!("function f(o) {{ {body} return k; }}");
    let alloc = Allocator::default();
    let parsed = parse_named_script(&alloc, &source);
    let scoping = build_scoping(&parsed.program).scoping;
    let scope = scoping
        .scope_descendants_from_root()
        .nth(1)
        .expect("the function scope");
    let symbol = scoping
        .get_binding(scope, "k".into())
        .expect("a binding named k");
    [
        never_rebound(&scoping, symbol),
        is_constant_binding(&scoping, symbol),
    ]
}

#[test]
fn a_binding_changed_without_a_write_reference_is_never_constant() {
    let wrong: Vec<_> = REBOUND
        .iter()
        .filter(|body| fixed(body) != [false; 2])
        .collect();
    assert!(wrong.is_empty(), "{wrong:?}");
}

#[test]
fn a_binding_with_one_value_stays_constant() {
    let wrong: Vec<_> = FIXED
        .iter()
        .filter(|body| fixed(body) != [true; 2])
        .collect();
    assert!(wrong.is_empty(), "{wrong:?}");
}
