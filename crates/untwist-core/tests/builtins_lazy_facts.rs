use oxc_allocator::Allocator;
use untwist_core::parse::parse_program;
use untwist_core::semantic::builtins::{
    audit_scans_for_tests, intact, scan, take_built_facts_for_tests, Builtins, Reliance,
};
use untwist_core::semantic::{build_scoping, has_module_syntax};

const STRING_CONCAT: Reliance = Reliance {
    roots: &["String"],
    members: &[("String", true, &["concat"])],
};

struct Judged {
    intact: bool,
    verdict: Builtins,
    built: Vec<&'static str>,
}

fn judge(source: &str) -> Judged {
    audit_scans_for_tests(true);
    let alloc = Allocator::default();
    let parsed = parse_program(&alloc, source);
    let sem = build_scoping(&parsed.program);
    let module = has_module_syntax(&parsed.program);
    take_built_facts_for_tests();
    let intact = intact(&parsed.program, &sem.scoping, module, &STRING_CONCAT);
    let verdict = scan(&parsed.program, &sem.scoping, module, false, &STRING_CONCAT).verdict;
    Judged {
        intact,
        verdict,
        built: take_built_facts_for_tests(),
    }
}

fn assert_judged(source: &str, verdict: Builtins, fact: &str) {
    let judged = judge(source);
    assert_eq!(judged.verdict, verdict, "{source}");
    assert_eq!(judged.intact, verdict == Builtins::Intact, "{source}");
    assert!(judged.built.contains(&fact), "{source}: {:?}", judged.built);
}

#[test]
fn a_numeric_key_read_still_builds_the_numeric_bindings() {
    assert_judged(
        "var a = [1, 2], c; for (var i = 0; i < 2; i++) c = a[i]; 'x'.concat(c);",
        Builtins::Intact,
        "numeric",
    );
    assert_judged(
        "var a = [1, 2]; function f(k) { return a[k]; } 'x'.concat(f);",
        Builtins::Aliased,
        "numeric",
    );
}

#[test]
fn a_numeric_key_write_to_the_string_prototype_still_builds_the_numeric_bindings() {
    assert_judged(
        "var i = 0; i = i + 1; var c = 'ab'[i]; String.prototype[i] = c;",
        Builtins::Written,
        "numeric",
    );
}

#[test]
fn a_call_key_never_builds_the_numeric_bindings() {
    let judged = judge("var a = [1]; function f() { return 0; } var c = a[f()];");
    assert_eq!(judged.verdict, Builtins::Aliased);
    assert!(!judged.built.contains(&"numeric"), "{:?}", judged.built);
}

#[test]
fn a_window_local_that_reaches_string_still_builds_the_window_locals() {
    assert_judged(
        "function h(e) { var w = e.target; Object.defineProperty(w, 'String', { value: 0 }); }",
        Builtins::Aliased,
        "windows",
    );
}

#[test]
fn an_escaped_window_local_with_a_window_write_resolves_the_deferred_escape() {
    assert_judged(
        "function h(e) { var w = e.target; g(w); } ({}).setTimeout = 1;",
        Builtins::Aliased,
        "windows",
    );
    let judged = judge("function h(e) { var w = e.target; g(1); } ({}).setTimeout = 1;");
    assert_eq!(judged.verdict, Builtins::Intact);
    assert!(!judged.built.contains(&"windows"), "{:?}", judged.built);
}

#[test]
fn a_plain_identifier_call_never_builds_the_window_locals() {
    let judged = judge("function f() { return 1; } function g() { var x = f(); f(x); }");
    assert_eq!(judged.verdict, Builtins::Intact);
    assert!(!judged.built.contains(&"windows"), "{:?}", judged.built);
}

#[test]
fn a_const_symbol_key_still_builds_the_numeric_bindings() {
    assert_judged(
        "const k = Symbol('k'); var o = {}; var v = o[k]; 'x'.concat(v);",
        Builtins::Intact,
        "numeric",
    );
    assert_judged(
        "const k = 'constructor'; var o = {}; var v = o[k]; 'x'.concat(v);",
        Builtins::Aliased,
        "numeric",
    );
}

#[test]
fn a_const_global_alias_still_builds_the_global_aliases() {
    assert_judged(
        "const g = globalThis; g.String.prototype.concat = function () {};",
        Builtins::Written,
        "aliases",
    );
    assert_judged(
        "const g = globalThis; g.foo = 1;",
        Builtins::Intact,
        "aliases",
    );
}

#[test]
fn a_var_alias_never_builds_the_global_aliases() {
    let judged = judge("var g = 1; function f() { var h = g; return h; }");
    assert_eq!(judged.verdict, Builtins::Intact);
    assert!(!judged.built.contains(&"aliases"), "{:?}", judged.built);
}

#[test]
fn the_numeric_bindings_ask_for_global_aliases_only_for_a_const_object() {
    let judged = judge(
        "var a = [1, 2], c, o = {}; o.x = 1; for (var i = 0; i < 2; i++) c = a[i]; 'x'.concat(c);",
    );
    assert_eq!(judged.verdict, Builtins::Intact);
    assert!(judged.built.contains(&"numeric"), "{:?}", judged.built);
    assert!(!judged.built.contains(&"aliases"), "{:?}", judged.built);
    assert_judged(
        "const o = globalThis; var a = [1, 2], c; o.x = 1; for (var i = 0; i < 2; i++) c = a[i]; 'x'.concat(c);",
        Builtins::Intact,
        "aliases",
    );
}

const ALIASES: [&str; 3] = [
    "f(String);",
    "const c = String.prototype; f(c);",
    "function h(e) { const w = e.target; Object.assign(w, { String: 0 }); }",
];

const LATER_WRITES: [&str; 9] = [
    "String = 0;",
    "String.prototype.concat = 0;",
    "String.prototype['con' + 'cat'] = 0;",
    "const k = 'concat'; String.prototype[k] = 0;",
    "delete String.prototype.concat;",
    "Object.defineProperty(String.prototype, 'concat', { value: 0 });",
    "Reflect.set(String.prototype, 'concat', 0);",
    "Object.assign(String.prototype, { concat: 0 });",
    "globalThis.String = 0;",
];

#[test]
fn a_write_after_an_alias_still_counts_as_written() {
    for alias in ALIASES {
        assert_eq!(judge(alias).verdict, Builtins::Aliased, "{alias}");
        for write in LATER_WRITES {
            let source = format!("{alias}\n{write}");
            assert_eq!(judge(&source).verdict, Builtins::Written, "{source}");
        }
    }
}

#[test]
fn a_possible_window_write_after_an_alias_never_builds_the_window_locals() {
    let judged =
        judge("f(String); function g(a, n) { a[lib.n].w[lib.key] = 1; a[n][lib.key] = 1; }");
    assert_eq!(judged.verdict, Builtins::Aliased);
    assert!(!judged.built.contains(&"windows"), "{:?}", judged.built);
}

#[test]
fn copied_names_after_an_alias_never_build_the_held_names() {
    let judged = judge("f(String); var s = { x: 1 }; Object.assign(lib.t, s);");
    assert_eq!(judged.verdict, Builtins::Aliased);
    assert!(!judged.built.contains(&"held"), "{:?}", judged.built);
}

#[test]
fn a_write_into_a_list_item_builds_the_window_locals_only_beside_an_event_path() {
    let judged = judge("function g(a, n) { a[n][lib.key] = 1; }");
    assert!(!judged.built.contains(&"windows"), "{:?}", judged.built);
    for path in [
        "e.composedPath()",
        "e?.composedPath?.()",
        "(e.composedPath)()",
        "(e?.composedPath)()",
        "e['composedPath']()",
        "e[`composedPath`]()",
        "e['composed' + 'Path']()",
        "e.composedPath().slice()",
        "(0, e.composedPath())",
    ] {
        assert_judged(
            &format!("function h(e) {{ const a = {path}; a[1][lib.key] = 1; }}"),
            Builtins::Aliased,
            "windows",
        );
    }
}
