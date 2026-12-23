use oxc_allocator::Allocator;
use untwist_core::parse::parse_program;
use untwist_core::semantic::builtins::{scan, Builtins, Reliance};
use untwist_core::semantic::{build_scoping, has_module_syntax};

const STRING_CONCAT: Reliance = Reliance {
    roots: &["String"],
    members: &[
        ("String", false, &["prototype"]),
        ("String", true, &["concat"]),
    ],
};

fn verdict(source: &str) -> Builtins {
    let alloc = Allocator::default();
    let parsed = parse_program(&alloc, source);
    let sem = build_scoping(&parsed.program);
    let module = has_module_syntax(&parsed.program);
    scan(&parsed.program, &sem.scoping, module, false, &STRING_CONCAT).verdict
}

fn with_verdict<'s>(sources: &[&'s str], wanted: Builtins) -> Vec<&'s str> {
    sources
        .iter()
        .copied()
        .filter(|source| verdict(source) == wanted)
        .collect()
}

#[test]
fn a_prototype_read_through_a_possible_window_is_not_intact() {
    let sources = [
        "document.defaultView.Object.getPrototypeOf(\"\").concat = f;",
        "const w = document.defaultView; w.Object.getPrototypeOf(\"\").concat = f;",
        "const w = document.defaultView; w.Reflect.getPrototypeOf(Object(\"\")).concat = f;",
        "const w = document.defaultView; w[\"Obj\" + \"ect\"].getPrototypeOf(\"\").concat = f;",
        "const w = document.defaultView; w.Object.getPrototypeOf.call(null, \"\").concat = f;",
        "const w = document.defaultView; const p = w.Object.getPrototypeOf(\"\"); p.concat = f;",
    ];
    assert_eq!(with_verdict(&sources, Builtins::Intact), [] as [&str; 0]);
}

#[test]
fn a_prototype_read_through_an_unknown_object_is_not_intact() {
    let sources = [
        "function p(w) { w.Object.getPrototypeOf(\"\").concat = f; }",
        "function p(w) { const O = w.Object; O.getPrototypeOf(\"\").concat = f; }",
        "function p(w) { w.Object[\"getProto\" + \"typeOf\"](\"\").concat = f; }",
        "function p(w) { w.Reflect.set(w.Reflect.getPrototypeOf(w.Object(\"\")), \"concat\", f); }",
        "s.w.Object.getPrototypeOf(\"\").concat = f;",
        "s[0].Object.getPrototypeOf(\"\").concat = f;",
        "g().Object.getPrototypeOf(\"\").concat = f;",
        "class A { go() { this.w.Object.getPrototypeOf(\"\").concat = f; } }",
    ];
    assert_eq!(with_verdict(&sources, Builtins::Intact), [] as [&str; 0]);
}

#[test]
fn a_prototype_owner_or_reader_that_is_kept_is_not_intact() {
    let sources = [
        "const O = w.Object; O.getPrototypeOf(\"\").concat = f;",
        "const g = w.Object.getPrototypeOf; g(\"\").concat = f;",
        "const { Object: O } = w; O.getPrototypeOf(\"\").concat = f;",
        "const { getPrototypeOf: g } = w.Object; g(\"\").concat = f;",
        "function p({ Object: O }) { O.getPrototypeOf(\"\").concat = f; }",
        "({ Object: O } = w); O.getPrototypeOf(\"\").concat = f;",
    ];
    assert_eq!(with_verdict(&sources, Builtins::Intact), [] as [&str; 0]);
}

#[test]
fn harmless_uses_of_a_prototype_owner_stay_intact() {
    let sources = [
        "window.Object.keys(x);",
        "w.Object.keys(x);",
        "const H = globalThis; H.Object.keys(x);",
        "function p(w) { return typeof w.Object; }",
        "function p(o) { return o.object.getPrototypeOf(o); }",
    ];
    assert_eq!(with_verdict(&sources, Builtins::Intact), sources);
}
