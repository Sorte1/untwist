mod common;

use common::ZeroSpans;
use oxc_allocator::Allocator;
use oxc_ast_visit::Visit;
use untwist_core::parse::parse_program;
use untwist_core::pass::{run_to_fixpoint, PassCtor, PassGroup, PassOptions};
use untwist_core::print::{print, PrintStyle};
use untwist_core::semantic::build_scoping;
use untwist_testing::assert_transform;

fn run_with_notes<'a>(alloc: &'a Allocator, source: &'a str) -> (String, Vec<String>) {
    common::run_ctors(
        alloc,
        source,
        &[untwist_deobfuscate::merge_object_assignments::boxed],
    )
}

fn function_level() -> PassOptions {
    PassOptions {
        nested_root: true,
        ..PassOptions::default()
    }
}

fn run_superset<'a>(alloc: &'a Allocator, source: &'a str) -> (String, Vec<String>) {
    let (code, report) = untwist_testing::transform_report(
        alloc,
        source,
        &[untwist_deobfuscate::merge_object_assignments::boxed],
        function_level(),
    );
    assert!(
        report.converged(),
        "passes did not converge: {:?}",
        report.stop
    );
    (
        code,
        report.notes.into_iter().map(|note| note.message).collect(),
    )
}

fn printed(source: &str) -> String {
    let alloc = Allocator::default();
    let parsed = parse_program(&alloc, source);
    print(&parsed.program, PrintStyle::Pretty)
}

#[test]
fn inline_properties_without_inlining_object() {
    assert_transform!(
        "function f(foo) {\n  const obj = {};\n  obj.foo = foo;\n  obj.bar = 1;\n  foo++;\n  return obj;\n}",
        [untwist_deobfuscate::merge_object_assignments::boxed],
        @r#"
    function f(foo) {
      const obj = {
        foo,
        bar: 1
      };
      foo++;
      return obj;
    }
    "#
    );
}

#[test]
fn inline_properties_and_object() {
    assert_transform!(
        "function f() {\n  const obj = {};\n  obj.foo = 'foo';\n  return obj;\n}",
        [untwist_deobfuscate::merge_object_assignments::boxed],
        @r#"
    function f() {
      return { foo: "foo" };
    }
    "#
    );
}

#[test]
fn computed_properties_are_normalised() {
    assert_transform!(
        "function f() {\n  const obj = {};\n  obj[\"a b c\"] = 1;\n  obj[1] = 2;\n  return obj;\n}",
        [untwist_deobfuscate::merge_object_assignments::boxed],
        @r#"
    function f() {
      return {
        "a b c": 1,
        1: 2
      };
    }
    "#
    );
}

#[test]
fn a_computed_key_that_is_not_a_literal_refuses_the_fold() {
    for (source, kept) in [
        (
            "function f() {\n  const obj = {};\n  obj[key] = 1;\n  return obj;\n}",
            "obj[key] = 1",
        ),
        (
            "function f() {\n  const obj = {};\n  obj.a = 1;\n  obj[key] = 2;\n  obj.b = 3;\n  return obj;\n}",
            "obj[key] = 2",
        ),
        (
            "function f() {\n  const obj = {};\n  obj[-1] = 2;\n  return obj;\n}",
            "obj[-1] = 2",
        ),
    ] {
        let alloc = Allocator::default();
        let (out, notes) = run_superset(&alloc, source);
        assert!(out.contains(kept), "{source} -> {out}");
        assert!(notes.is_empty(), "{source} -> {notes:?}");
    }
}

#[test]
fn a_proto_key_refuses_the_fold() {
    for source in [
        "const obj = {};\nobj.__proto__ = a;\nobj.__proto__ = b;",
        "const obj = {};\nobj[\"__proto__\"] = a;\nobj[\"__proto__\"] = b;",
        "const obj = {};\nobj.__proto__ = a;\nlog(obj);",
        "const obj = { __proto__: x };\nobj.k = 1;\nlog(obj);",
    ] {
        let alloc = Allocator::default();
        let (out, notes) = run_superset(&alloc, source);
        assert_eq!(out, printed(source), "{source}");
        assert!(notes.is_empty(), "{source} -> {notes:?}");
    }
}

#[test]
fn the_fold_keeps_the_assignments_before_a_refused_key() {
    assert_transform!(
        "function f() {\n  const obj = {};\n  obj.a = 1;\n  obj.__proto__ = p;\n  return obj;\n}",
        [untwist_deobfuscate::merge_object_assignments::boxed],
        @r#"
    function f() {
      const obj = { a: 1 };
      obj.__proto__ = p;
      return obj;
    }
    "#
    );
}

#[test]
fn a_value_that_can_run_code_refuses_the_fold() {
    for source in [
        "const obj = {};\nobj.a = new X();\nlog(obj);",
        "const obj = {};\nobj.a = t`x`;\nlog(obj);",
        "const obj = {};\nobj.a = await p;\nlog(obj);",
        "const obj = {};\nobj.a = import(\"m\");\nlog(obj);",
        "function* g() {\n  const obj = {};\n  obj.a = yield 1;\n  log(obj);\n}",
    ] {
        let alloc = Allocator::default();
        let (out, notes) = run_superset(&alloc, source);
        assert_eq!(out, printed(source), "{source}");
        assert!(notes.is_empty(), "{source} -> {notes:?}");
    }
}

fn run_mode(source: &str, extended: bool) -> String {
    let alloc = Allocator::default();
    let (code, report) = untwist_testing::transform_report(
        &alloc,
        source,
        &[untwist_deobfuscate::merge_object_assignments::boxed],
        PassOptions {
            extended,
            ..PassOptions::default()
        },
    );
    assert!(report.converged(), "{:?}", report.stop);
    code
}

const A_VALUE_THAT_THROWS: &str = "function f() {\n  try {\n    var o = {};\n    o.a = 1;\n    o.b = missing;\n  } catch (e) {\n    console.log(o.a);\n  }\n}\nf();";
const A_VALUE_BEHIND_A_GETTER: &str = "function n() {\n  var peek = function () {\n    return o;\n  };\n  var holder = {\n    get q() {\n      return peek().a;\n    }\n  };\n  var o = {};\n  o.a = 1;\n  o.b = holder.q;\n  console.log(o.b);\n}\nn();";
const A_VALUE_READ_BEFORE_ITS_LET: &str = "function t() {\n  try {\n    var o = {};\n    o.a = 1;\n    o.b = later;\n  } catch (e) {\n    console.log(o.a);\n  }\n  let later = 2;\n}\nt();";
const A_VALUE_READ_BEFORE_ITS_PARAMETER: &str = "function d(first = (() => {\n  try {\n    var o = {};\n    o.a = 1;\n    o.b = second;\n  } catch (e) {\n    return o.a;\n  }\n})(), second) {\n  console.log(first);\n}\nd();";

#[test]
fn a_value_that_can_throw_or_run_a_getter_is_not_folded_past() {
    for source in [
        A_VALUE_THAT_THROWS,
        A_VALUE_BEHIND_A_GETTER,
        A_VALUE_READ_BEFORE_ITS_LET,
        A_VALUE_READ_BEFORE_ITS_PARAMETER,
    ] {
        for extended in [true, false] {
            let code = run_mode(source, extended);
            assert!(code.contains("o.b ="), "extended={extended}: {code}");
            untwist_testing::node::assert_node_agrees(source, &code);
        }
    }
}

#[test]
fn a_value_that_is_not_provably_inert_refuses_the_fold() {
    for value in [
        "other.b",
        "other[0]",
        "missing",
        "this",
        "`${text}`",
        "-count",
        "count + 1",
        "count == 1",
        "key in other",
        "[...items]",
        "{ ...other }",
        "{ [missing]: 1 }",
        "{ a: other.b }",
        "[other.b]",
        "class {}",
        "outer",
        "flag ? other.b : 1",
        "flag || other.b",
        "typeof other.b",
        "void other.b",
    ] {
        let source = format!(
            "const outer = 1;\nfunction f(other, text, count, key, items, flag) {{\n  try {{\n    const obj = {{}};\n    obj.a = {value};\n    return [obj, obj];\n  }} finally {{}}\n}}"
        );
        for extended in [true, false] {
            let code = run_mode(&source, extended);
            assert_eq!(code, printed(&source), "extended={extended}: {value}");
        }
    }
}

#[test]
fn a_member_read_or_arithmetic_folds_when_nothing_can_see_the_object() {
    for value in [
        "other.b",
        "other[0]",
        "missing",
        "this",
        "`${text}`",
        "-count",
        "count + 1",
        "count == 1",
        "{ a: other.b }",
        "[other.b]",
        "outer",
        "flag ? other.b : 1",
        "flag || other.b",
        "typeof other.b",
        "void other.b",
    ] {
        let source = format!(
            "const outer = 1;\nfunction f(other, text, count, flag) {{\n  const obj = {{}};\n  obj.a = {value};\n  return [obj, obj];\n}}"
        );
        for extended in [true, false] {
            let code = run_mode(&source, extended);
            assert!(!code.contains("obj.a ="), "extended={extended}: {code}");
        }
    }
}

#[test]
fn a_value_that_may_run_code_another_way_still_refuses_the_fold() {
    for value in [
        "key in other",
        "[...items]",
        "{ ...other }",
        "{ [missing]: 1 }",
        "class {}",
        "other?.b",
        "(count = 2)",
        "count++",
    ] {
        let source = format!(
            "function f(other, count, key, items) {{\n  const obj = {{}};\n  obj.a = {value};\n  return [obj, obj];\n}}"
        );
        for extended in [true, false] {
            let code = run_mode(&source, extended);
            assert_eq!(code, printed(&source), "extended={extended}: {value}");
        }
    }
}

#[test]
fn a_value_that_cannot_throw_or_run_code_still_folds() {
    for value in [
        "1",
        "\"text\"",
        "null",
        "true",
        "undefined",
        "void 0",
        "!0",
        "-1",
        "1 + 2",
        "`plain`",
        "10n",
        "/x/g",
        "function () {\n    return missing.x;\n  }",
        "() => other.y",
        "[1, \"x\", early]",
        "{ n: null }",
        "{ \"quoted\": early }",
        "param",
        "hoisted",
        "early",
        "declared",
        "Before",
        "typeof missing",
        "typeof param",
        "param === early",
        "param ? early : 2",
        "param || early",
    ] {
        let source = format!(
            "function f(param) {{\n  var hoisted = 1;\n  const early = 2;\n  class Before {{}}\n  const obj = {{}};\n  obj.a = {value};\n  return [obj, obj];\n  function declared() {{}}\n}}"
        );
        for extended in [true, false] {
            let code = run_mode(&source, extended);
            assert!(!code.contains("obj.a ="), "extended={extended}: {code}");
            assert!(
                code.contains("const obj = {"),
                "extended={extended}: {code}"
            );
        }
    }
}

#[test]
fn a_lexical_binding_counts_as_initialised_only_after_an_earlier_statement_of_the_same_list() {
    for (source, folds) in [
        (
            "let k = 1;\nconst obj = {};\nobj.a = k;\nlog(obj, obj);",
            true,
        ),
        (
            "const [k] = list;\nconst obj = {};\nobj.a = k;\nlog(obj, obj);",
            true,
        ),
        (
            "const obj = {};\nobj.a = k;\nlet k = 1;\nlog(obj, obj);",
            false,
        ),
        (
            "let k = 1;\n{\n  const obj = {};\n  obj.a = k;\n  log(obj, obj);\n}",
            false,
        ),
        (
            "let k = 1;\nfunction f() {\n  try {\n    const obj = {};\n    obj.a = k;\n    return [obj, obj];\n  } finally {\n  }\n}",
            false,
        ),
        (
            "let k = 1;\nfunction f() {\n  const obj = {};\n  obj.a = k;\n  return [obj, obj];\n}",
            true,
        ),
    ] {
        for extended in [true, false] {
            let code = run_mode(source, extended);
            assert_eq!(
                !code.contains("obj.a ="),
                folds,
                "extended={extended}: {code}"
            );
        }
    }
}

const A_DELETED_BINDING: &str =
    "function g() {\n  var o = { a: 1, b: \"x\" };\n  console.log(delete o);\n}\ng();";
const A_DELETED_BINDING_IN_PARENTHESES: &str =
    "function g() {\n  var o = { a: 1 };\n  console.log(delete (o));\n}\ng();";
const A_FOLDED_THEN_DELETED_BINDING: &str =
    "function g() {\n  var o = {};\n  o.a = 1;\n  console.log(delete o);\n}\ng();";
const AN_UPDATED_BINDING: &str =
    "function g() {\n  var o = { a: 1 };\n  console.log(o++);\n}\ng();";
const AN_ASSIGNED_BINDING: &str =
    "function g() {\n  var o = { a: 1 };\n  console.log(o = 2);\n}\ng();";
const A_COMPOUND_ASSIGNED_BINDING: &str =
    "function g() {\n  var o = { a: 1 };\n  console.log(o += \"x\");\n}\ng();";

#[test]
fn a_literal_is_not_inlined_into_a_delete_an_update_or_an_assignment_target() {
    for source in [
        A_DELETED_BINDING,
        A_DELETED_BINDING_IN_PARENTHESES,
        A_FOLDED_THEN_DELETED_BINDING,
        AN_UPDATED_BINDING,
        AN_ASSIGNED_BINDING,
        A_COMPOUND_ASSIGNED_BINDING,
    ] {
        for extended in [true, false] {
            let code = run_mode(source, extended);
            assert!(code.contains("var o = {"), "extended={extended}: {code}");
            untwist_testing::node::assert_node_agrees(source, &code);
        }
    }
}

fn single_use_literals(count: usize) -> String {
    (0..count)
        .map(|index| format!("const v{index} = {{ k: {index} }};\nuse(v{index});\n"))
        .collect()
}

fn inline_single_use_literals(count: usize) -> (String, std::time::Duration) {
    let source = single_use_literals(count);
    let alloc = Allocator::default();
    let started = std::time::Instant::now();
    let (code, report) = untwist_testing::transform_report(
        &alloc,
        &source,
        &[untwist_deobfuscate::merge_object_assignments::boxed],
        function_level(),
    );
    let elapsed = started.elapsed();
    assert!(report.converged(), "{:?}", report.stop);
    (code, elapsed)
}

fn quickest_inline_of(count: usize) -> std::time::Duration {
    (0..INLINE_TIMING_RUNS)
        .map(|_| inline_single_use_literals(count).1)
        .min()
        .expect("at least one timed run")
}

const INLINE_TIMING_RUNS: usize = 3;
const SMALL_LITERAL_RUN: usize = 1_500;
const LITERAL_RUN_GROWTH: usize = 8;
const LINEAR_GROWTH_ALLOWANCE: u32 = 3;

#[test]
fn every_single_use_literal_in_a_long_run_is_inlined() {
    let count = 400;
    let (code, _) = inline_single_use_literals(count);
    assert!(!code.contains("const v"), "{code}");
    for index in [0, 1, count / 2, count - 1] {
        assert!(code.contains(&format!("use({{ k: {index} }});")), "{code}");
    }
}

#[test]
fn inlining_single_use_literals_scales_with_the_program_not_its_square() {
    let small = quickest_inline_of(SMALL_LITERAL_RUN);
    let large = quickest_inline_of(SMALL_LITERAL_RUN * LITERAL_RUN_GROWTH);
    let allowed = small * (LITERAL_RUN_GROWTH as u32) * LINEAR_GROWTH_ALLOWANCE;
    assert!(
        large <= allowed,
        "{SMALL_LITERAL_RUN} literals took {small:?}, {LITERAL_RUN_GROWTH} times as many took {large:?}"
    );
}

#[test]
fn a_read_that_may_run_before_the_declaration_refuses_the_inline() {
    for source in [
        "console.log(o);\nvar o = { a: 1 };",
        "log(o);\nconst o = { a: 1 };",
        "log(o);\nconst o = {};\no.a = 1;",
    ] {
        let alloc = Allocator::default();
        let (out, notes) = run_superset(&alloc, source);
        assert!(out.contains("log(o)"), "{source} -> {out}");
        assert!(
            notes
                .iter()
                .any(|note| note.contains("merge_object_use_before_init")),
            "{source} -> {notes:?}"
        );
    }
}

#[test]
fn the_folded_literal_is_also_refused_before_the_declaration_under_conservative() {
    let source = "log(o);\nconst o = {};\no.a = 1;";
    let alloc = Allocator::default();
    let (out, notes) = run_with_notes(&alloc, source);
    assert_eq!(out.trim(), "log(o);\nconst o = { a: 1 };");
    assert!(
        notes
            .iter()
            .any(|note| note.contains("merge_object_use_before_init")),
        "{notes:?}"
    );
}

fn extended(source: &str) -> String {
    let alloc = Allocator::default();
    common::run_ctors_extended(
        &alloc,
        source,
        &[untwist_deobfuscate::merge_object_assignments::boxed],
    )
}

#[test]
fn a_literal_overwritten_by_a_sloppy_block_function_is_not_inlined() {
    let control = extended("function f() {\n  var o = { a: 1, b: \"x\" };\n  {\n    function p() {}\n  }\n  return typeof g(o);\n}");
    assert!(control.contains("g({"), "{control}");
    let source = "function f() {\n  var o = { a: 1, b: \"x\" };\n  {\n    function o() {}\n  }\n  return typeof g(o);\n}";
    let code = extended(source);
    assert_eq!(code.trim(), printed(source).trim());
}

#[test]
fn keys_of_an_object_a_sloppy_block_function_overwrites_are_not_inlined() {
    let control = extended("function f() {\n  var o = {};\n  o.a = 1;\n  o.b = \"x\";\n  {\n    function p() {}\n  }\n  return typeof o.a;\n}");
    assert!(!control.contains("typeof o.a"), "{control}");
    let code = extended("function f() {\n  var o = {};\n  o.a = 1;\n  o.b = \"x\";\n  {\n    function o() {}\n  }\n  return typeof o.a;\n}");
    assert!(code.contains("typeof o.a"), "{code}");
}

#[test]
fn a_strict_function_still_inlines_past_a_block_function() {
    let code = extended("function f() {\n  \"use strict\";\n  var o = { a: 1 };\n  {\n    function o() {}\n  }\n  return typeof g(o);\n}");
    assert!(code.contains("g({ a: 1 })"), "{code}");
}

#[test]
fn a_scope_hazard_refuses_the_inline() {
    for source in [
        "const o = { a: 1 };\neval(\"o\");\nuse(o);",
        "with (x) {\n  y;\n}\nconst o = { a: 1 };\nuse(o);",
    ] {
        let alloc = Allocator::default();
        let (out, notes) = run_superset(&alloc, source);
        assert!(out.contains("const o = {"), "{source} -> {out}");
        assert!(notes.is_empty(), "{source} -> {notes:?}");
    }
}

#[test]
fn a_scope_hazard_refuses_the_fold_as_well() {
    for source in [
        "with (o) {\n  var obj = {};\n  obj.a = p;\n}",
        "eval(\"x\");\nvar obj = {};\nobj.a = p;",
    ] {
        let alloc = Allocator::default();
        let (out, notes) = run_with_notes(&alloc, source);
        assert_eq!(out, printed(source), "conservative: {source}");
        assert!(notes.is_empty(), "conservative: {source} -> {notes:?}");
        let alloc = Allocator::default();
        let (out, notes) = run_superset(&alloc, source);
        assert_eq!(out, printed(source), "superset: {source}");
        assert!(notes.is_empty(), "superset: {source} -> {notes:?}");
    }
}

#[test]
fn a_circular_or_call_valued_assignment_is_refused() {
    for source in [
        "const obj = {};\nobj.foo = obj;",
        "const obj = {};\nobj.foo = fn();",
    ] {
        let alloc = Allocator::default();
        let (out, notes) = run_with_notes(&alloc, source);
        assert_eq!(out, printed(source), "{source}");
        assert!(notes.is_empty(), "{source} -> {notes:?}");
    }
}

#[test]
fn the_object_is_not_inlined_into_a_repeated_call_context() {
    for source in [
        "const obj = {};\nobj.foo = 1;\nfunction f() { return obj; }",
        "const obj = {};\nobj.foo = 1;\nconst f = () => obj;",
        "const obj = {};\nobj.foo = 1;\nconst obj2 = { f() { return obj; } };",
        "const obj = {};\nobj.foo = 1;\nclass C { f = obj; }",
        "const obj = {};\nobj.foo = 1;\nwhile (i < 2) { arr.push(obj); }",
        "const obj = {};\nobj.foo = 1;\ndo { arr.push(obj); } while (i < 2);",
        "const obj = {};\nobj.foo = 1;\nfor (let i = 0; i < 2; i++) { arr.push(obj); }",
        "const obj = {};\nobj.foo = 1;\nfor (const item of items) { arr.push(obj); }",
        "const obj = {};\nobj.foo = 1;\nfor (const key in [1, 2]) { arr.push(obj); }",
    ] {
        let alloc = Allocator::default();
        let out = run_with_notes(&alloc, source).0;
        assert!(
            out.contains("const obj = {"),
            "conservative: {source} -> {out}"
        );
        assert!(out.contains("foo: 1"), "conservative: {source} -> {out}");
        let alloc = Allocator::default();
        let out = run_superset(&alloc, source).0;
        assert!(out.contains("const obj = {"), "superset: {source} -> {out}");
        assert!(out.contains("foo: 1"), "superset: {source} -> {out}");
    }
}

#[test]
fn a_shape_the_fold_refuses_leaves_the_statement_list_byte_identical_and_silent() {
    for source in [
        "const obj = {};\nlog(obj);\nobj.foo = 1;",
        "const obj = { a: 1 };\nobj.foo = 2;",
        "let obj = {};\nobj = other;\nobj.foo = 1;",
        "const obj = {};\nother.foo = 1;\nlog(obj);",
        "const obj = {};\nobj.foo ||= 1;",
        "while (x) var obj = { a: 1 };\nlog(obj);",
        "const obj = { a: 1 };\nexport { obj };",
        "const obj = { a: fn() };\nlog(obj);",
    ] {
        let alloc = Allocator::default();
        let (out, notes) = run_with_notes(&alloc, source);
        assert_eq!(out, printed(source), "conservative: {source}");
        assert!(notes.is_empty(), "conservative: {source} -> {notes:?}");
        let alloc = Allocator::default();
        let (out, notes) = run_superset(&alloc, source);
        assert_eq!(out, printed(source), "superset: {source}");
        assert!(notes.is_empty(), "superset: {source} -> {notes:?}");
    }
}

#[test]
fn conservative_mode_inlines_only_a_literal_the_fold_produced() {
    let kept = "const o = { a: 1 };\nuse(o);";
    let alloc = Allocator::default();
    assert_eq!(run_with_notes(&alloc, kept).0, printed(kept));

    let merged = "const o = {};\no.a = 1;\nuse(o);";
    let alloc = Allocator::default();
    assert_eq!(run_with_notes(&alloc, merged).0.trim(), "use({ a: 1 });");
}

#[test]
fn the_superset_inlines_a_pre_populated_literal_as_well() {
    for source in [
        "const o = { a: 1 };\nuse(o);",
        "const o = {};\no.a = 1;\nuse(o);",
    ] {
        let alloc = Allocator::default();
        let (out, notes) = run_superset(&alloc, source);
        assert_eq!(out.trim(), "use({ a: 1 });", "{source}");
        assert!(notes.is_empty(), "{source} -> {notes:?}");
    }
}

#[test]
fn the_fold_stops_at_the_first_statement_that_is_not_an_assignment() {
    assert_transform!(
        "function f() {\n  const obj = {};\n  obj.foo = 1;\n  log(obj);\n  obj.bar = 2;\n  return obj;\n}",
        [untwist_deobfuscate::merge_object_assignments::boxed],
        @r#"
    function f() {
      const obj = { foo: 1 };
      log(obj);
      obj.bar = 2;
      return obj;
    }
    "#
    );
}

#[test]
fn a_reference_in_the_declarations_own_statement_list_is_inlined() {
    assert_transform!(
        "const obj = {};\nobj.foo = 1;\nlog(obj);",
        [untwist_deobfuscate::merge_object_assignments::boxed],
        @"log({ foo: 1 });"
    );
}

#[test]
fn conservative_merges_any_computed_key_and_names_the_hazard_it_adopts() {
    for (source, merged) in [
        (
            "const k = \"a\";\nconst obj = {};\nobj[k] = 1;\nlog(obj);",
            "[k]: 1",
        ),
        ("const obj = {};\nobj[fn()] = 1;\nlog(obj);", "[fn()]: 1"),
        ("const obj = {};\nobj[a.b] = 1;\nlog(obj);", "[a.b]: 1"),
        ("const obj = {};\nobj[-1] = 1;\nlog(obj);", "[-1]: 1"),
        ("const obj = {};\nobj[p] = 1;\nlog(obj);", "[p]: 1"),
    ] {
        let alloc = Allocator::default();
        let (out, notes) = run_with_notes(&alloc, source);
        assert!(out.contains(merged), "{source} -> {out}");
        assert!(
            notes
                .iter()
                .any(|note| note == untwist_deobfuscate::notes::MERGE_ADOPTED_DYNAMIC_KEY),
            "{source} -> {notes:?}"
        );
    }
}

#[test]
fn the_default_merges_only_a_computed_key_that_resolves_to_a_safe_literal() {
    for (source, merged) in [
        (
            "const k = \"a b\";\nconst obj = {};\nobj[k] = 1;\nlog(obj);",
            "[k]: 1",
        ),
        (
            "const k = 7;\nconst obj = {};\nobj[k] = 1;\nlog(obj);",
            "[k]: 1",
        ),
        (
            "const k = `a`;\nconst obj = {};\nobj[k] = 1;\nlog(obj);",
            "[k]: 1",
        ),
    ] {
        let alloc = Allocator::default();
        let (out, notes) = run_superset(&alloc, source);
        assert!(out.contains(merged), "{source} -> {out}");
        assert!(notes.is_empty(), "{source} -> {notes:?}");
    }
}

fn run_unsafe_lane<'a>(alloc: &'a Allocator, source: &'a str) -> String {
    let (code, report) = untwist_testing::transform_report(
        alloc,
        source,
        &[untwist_deobfuscate::merge_object_assignments::boxed],
        PassOptions {
            unsafe_transforms: true,
            ..PassOptions::default()
        },
    );
    assert!(report.converged(), "{:?}", report.stop);
    code
}

const A_SYMBOL_KEYED_RUN: &str = "const tag = Symbol(\"tag\");\nconst other = Symbol.for(f());\nconst obj = {};\nobj[tag] = 1;\nobj[other] = 2;\nobj.b = 3;\nlog(obj);";

#[test]
fn the_unsafe_lane_merges_a_computed_key_bound_to_a_fresh_symbol() {
    let alloc = Allocator::default();
    let out = run_unsafe_lane(&alloc, A_SYMBOL_KEYED_RUN);
    assert!(out.contains("[tag]: 1"), "{out}");
    assert!(out.contains("[other]: 2"), "{out}");
    assert!(out.contains("b: 3"), "{out}");
    let (safe, _) = run_superset(&alloc, A_SYMBOL_KEYED_RUN);
    assert!(safe.contains("obj[tag] = 1"), "{safe}");
}

#[test]
fn the_unsafe_lane_refuses_a_symbol_key_it_cannot_prove_fresh() {
    for source in [
        "function Symbol(x) {\n  return x;\n}\nconst tag = Symbol(\"__proto__\");\nconst obj = {};\nobj[tag] = 1;\nlog(obj);",
        "let tag = Symbol(\"t\");\ntag = g;\nconst obj = {};\nobj[tag] = 1;\nlog(obj);",
        "const tag = Symbol.keyFor(s);\nconst obj = {};\nobj[tag] = 1;\nlog(obj);",
        "const tag = String(\"__proto__\");\nconst obj = {};\nobj[tag] = 1;\nlog(obj);",
    ] {
        let alloc = Allocator::default();
        let out = run_unsafe_lane(&alloc, source);
        assert!(out.contains("obj[tag] = 1"), "{source} -> {out}");
    }
}

const A_WELL_KNOWN_SYMBOL_RUN: &str = "function f(a) {\n  const obj = {};\n  obj[Symbol.iterator] = function () {\n    return g(a);\n  };\n  obj.b = 3;\n  return obj;\n}\nlog(f(1));";

#[test]
fn the_unsafe_lane_merges_a_well_known_symbol_key() {
    let alloc = Allocator::default();
    let out = run_unsafe_lane(&alloc, A_WELL_KNOWN_SYMBOL_RUN);
    assert!(out.contains("[Symbol.iterator]: function"), "{out}");
    assert!(out.contains("b: 3"), "{out}");
    let (safe, _) = run_superset(&alloc, A_WELL_KNOWN_SYMBOL_RUN);
    assert!(safe.contains("obj[Symbol.iterator] = function"), "{safe}");
}

#[test]
fn a_symbol_method_that_names_the_object_stops_the_run() {
    let alloc = Allocator::default();
    let source = "function f(a) {\n  const obj = {};\n  obj[Symbol.iterator] = function () {\n    return g(obj);\n  };\n  return obj;\n}\nlog(f(1));";
    let out = run_unsafe_lane(&alloc, source);
    assert!(out.contains("obj[Symbol.iterator] = function"), "{out}");
}

#[test]
fn the_unsafe_lane_refuses_a_symbol_member_it_cannot_trust() {
    for source in [
        "function f(Symbol) {\n  const obj = {};\n  obj[Symbol.iterator] = 1;\n  return obj;\n}\nlog(f(g));",
        "Symbol = g;\nconst obj = {};\nobj[Symbol.iterator] = 1;\nlog(obj);",
        "const obj = {};\nobj[Symbol[k]] = 1;\nlog(obj);",
        "const obj = {};\nobj[Symbol.iterator.description] = 1;\nlog(obj);",
        "const obj = {};\nobj[Symbol?.iterator] = 1;\nlog(obj);",
    ] {
        let alloc = Allocator::default();
        let out = run_unsafe_lane(&alloc, source);
        assert!(out.contains("obj[Symbol"), "{source} -> {out}");
    }
}

#[test]
fn the_default_refuses_a_computed_key_it_cannot_resolve_to_a_safe_literal() {
    for (source, kept) in [
        (
            "const obj = {};\nobj[fn()] = 1;\nlog(obj);",
            "obj[fn()] = 1",
        ),
        (
            "const k = fn();\nconst obj = {};\nobj[k] = 1;\nlog(obj);",
            "obj[k] = 1",
        ),
        (
            "const k = a.b;\nconst obj = {};\nobj[k] = 1;\nlog(obj);",
            "obj[k] = 1",
        ),
        (
            "function f(k) {\n  const obj = {};\n  obj[k] = 1;\n  log(obj);\n}",
            "obj[k] = 1",
        ),
        (
            "let k = \"a\";\nk = \"b\";\nconst obj = {};\nobj[k] = 1;\nlog(obj);",
            "obj[k] = 1",
        ),
        (
            "const k = \"__proto__\";\nconst obj = {};\nobj[k] = 1;\nlog(obj);",
            "obj[k] = 1",
        ),
        ("const obj = {};\nobj[p] = 1;\nlog(obj);", "obj[p] = 1"),
    ] {
        let alloc = Allocator::default();
        let (out, notes) = run_superset(&alloc, source);
        assert!(out.contains(kept), "{source} -> {out}");
        assert!(notes.is_empty(), "{source} -> {notes:?}");
    }
}

#[test]
fn a_rebound_object_merges_when_every_write_follows_an_inert_run() {
    for source in [
        "let obj = {};\nobj.a = 1;\nobj.b = v;\nobj = other;\nlog(obj);",
        "let obj = {};\nobj.a = null;\nlog(obj);\nobj = other;",
    ] {
        let alloc = Allocator::default();
        let (out, notes) = run_with_notes(&alloc, source);
        assert!(out.contains("obj = {"), "conservative: {source} -> {out}");
        assert!(!out.contains("obj.a ="), "conservative: {source} -> {out}");
        assert!(notes.is_empty(), "conservative: {source} -> {notes:?}");
        let alloc = Allocator::default();
        let (out, notes) = run_superset(&alloc, source);
        assert!(out.contains("obj = {"), "superset: {source} -> {out}");
        assert!(!out.contains("obj.a ="), "superset: {source} -> {out}");
        assert!(notes.is_empty(), "superset: {source} -> {notes:?}");
    }
}

const REBOUND_RUNS: [&str; 4] = [
    "let obj = {};\nobj.a = 1;\nfunction later() { obj = other; }\nlog(obj);",
    "function f() {\n  var obj = {};\n  obj.a = function () {};\n  obj[2] = 1;\n  if (g) obj = 1;\n  return obj;\n}",
    "for (;;) {\n  let obj = {};\n  obj.a = 1;\n  if (g) obj = 1;\n  log(obj);\n}",
    "function f(v) {\n  switch (v) {\n    case 1:\n      let obj = {};\n      obj.a = v;\n      if (g) obj = 1;\n      return obj;\n  }\n}",
];

const REBOUND_RUNS_KEPT: [&str; 9] = [
    "let obj = {};\nobj = other;\nobj.a = 1;\nlog(obj);",
    "obj = other;\nvar obj = {};\nobj.a = 1;\nlog(obj);",
    "var obj = {};\nobj.a = 1;\nfunction later() { obj = other; }\nlog(obj);",
    "let obj = {};\nobj.a = other.b;\nobj = other;\nlog(obj);",
    "let obj = {};\nobj.a = fn();\nobj = other;\nlog(obj);",
    "let obj = {};\nobj[k] = 1;\nfunction later() { obj = other; }\nlog(obj);",
    "const k = \"toString\";\nlet obj = {};\nobj[k] = 1;\nfunction later() { obj = other; }\nlog(obj);",
    "let obj = {};\nobj.valueOf = 1;\nfunction later() { obj = other; }\nlog(obj);",
    "let obj = {};\nobj.a = 1;\nobj.valueOf = 2;\nfunction later() { obj = other; }\nlog(obj);",
];

#[test]
fn the_unsafe_lane_merges_a_rebound_object_when_nothing_can_run_inside_the_run() {
    for source in REBOUND_RUNS {
        let alloc = Allocator::default();
        let out = run_unsafe_lane(&alloc, source);
        assert!(!out.contains("obj.a ="), "{source} -> {out}");
    }
    for source in REBOUND_RUNS_KEPT {
        let alloc = Allocator::default();
        let out = run_unsafe_lane(&alloc, source);
        assert_eq!(out, printed(source), "{source}");
    }
}

#[test]
fn a_rebound_object_is_refused_when_the_write_is_anywhere_else() {
    for source in REBOUND_RUNS.into_iter().chain(REBOUND_RUNS_KEPT) {
        let alloc = Allocator::default();
        let (out, notes) = run_with_notes(&alloc, source);
        assert_eq!(out, printed(source), "conservative: {source}");
        assert!(notes.is_empty(), "conservative: {source} -> {notes:?}");
        let alloc = Allocator::default();
        let (out, notes) = run_superset(&alloc, source);
        assert_eq!(out, printed(source), "superset: {source}");
        assert!(notes.is_empty(), "superset: {source} -> {notes:?}");
    }
}

const C_DECLARED_LAST: &str = "var a = {};\na.k1 = 1;\nvar b = {};\nb.k2 = 2;\nvar c = { k3: 3 };\nconsole.log(a.k1, b.k2, c.k3);";
const C_DECLARED_FIRST: &str = "var c = { k3: 3 };\nvar a = {};\na.k1 = 1;\nvar b = {};\nb.k2 = 2;\nconsole.log(a.k1, b.k2, c.k3);";
const ONE_FOLD_BEFORE_C: &str =
    "var a = {};\na.k1 = 1;\nvar c = { k3: 3 };\nconsole.log(a.k1, c.k3);";
const C_READ_TWICE: &str =
    "var a = {};\na.k1 = 1;\nvar c = { k3: 3 };\nconsole.log(a.k1, c.k3, c.k3);";

#[test]
fn conservative_keeps_a_literal_the_fold_never_merged() {
    for (source, expected) in [
        (
            ONE_FOLD_BEFORE_C,
            "var c = { k3: 3 };\nconsole.log({ k1: 1 }.k1, c.k3);",
        ),
        (
            C_DECLARED_LAST,
            "var c = { k3: 3 };\nconsole.log({ k1: 1 }.k1, { k2: 2 }.k2, c.k3);",
        ),
        (
            C_DECLARED_FIRST,
            "var c = { k3: 3 };\nconsole.log({ k1: 1 }.k1, { k2: 2 }.k2, c.k3);",
        ),
        (
            C_READ_TWICE,
            "var c = { k3: 3 };\nconsole.log({ k1: 1 }.k1, c.k3, c.k3);",
        ),
    ] {
        let alloc = Allocator::default();
        assert_eq!(
            run_with_notes(&alloc, source).0.trim(),
            expected,
            "{source}"
        );
    }
}

#[test]
fn the_default_candidate_set_is_unchanged_by_the_span_key() {
    for (source, expected) in [
        (
            ONE_FOLD_BEFORE_C,
            "console.log({ k1: 1 }.k1, { k3: 3 }.k3);",
        ),
        (
            C_DECLARED_LAST,
            "console.log({ k1: 1 }.k1, { k2: 2 }.k2, { k3: 3 }.k3);",
        ),
        (
            C_DECLARED_FIRST,
            "console.log({ k1: 1 }.k1, { k2: 2 }.k2, { k3: 3 }.k3);",
        ),
        (
            C_READ_TWICE,
            "var c = { k3: 3 };\nconsole.log({ k1: 1 }.k1, c.k3, c.k3);",
        ),
    ] {
        let alloc = Allocator::default();
        assert_eq!(run_superset(&alloc, source).0.trim(), expected, "{source}");
    }
}

#[test]
fn a_merged_property_carries_a_real_synthetic_span() {
    let alloc = Allocator::default();
    let source = "function hi() {\n  var o = {};\n  o.a = 1;\n  o.b = 2;\n  use(o);\n}";
    let mut parsed = parse_program(&alloc, source);
    let sem = build_scoping(&parsed.program);
    let ctors: Vec<PassCtor<'_>> = vec![untwist_deobfuscate::merge_object_assignments::boxed];
    let mut group = PassGroup::from_ctors(&ctors, PassOptions::default());
    let (_sem, _report) = run_to_fixpoint(&alloc, &mut parsed.program, sem, &mut group);
    let mut scan = ZeroSpans::default();
    scan.visit_program(&parsed.program);
    assert!(
        scan.0.is_empty(),
        "nodes the fold synthesised still carry Span::new(0, 0): {:?}",
        scan.0
    );
}

#[test]
fn a_fold_freezes_one_declaration_not_one_assignment() {
    let (code, _notes) = common::run_all_stages(
        "function hi() {\n  var o = {};\n  o.a = 1;\n  o.b = 2;\n  o.c = 3;\n  use(o);\n}",
    );
    assert_eq!(
        code.trim(),
        "function hi() {\n  use({\n    a: 1,\n    b: 2,\n    c: 3\n  });\n}"
    );
    let (again, _notes) = common::run_all_stages(&code);
    assert_eq!(again.trim(), code.trim(), "the fold is not idempotent");
}

const PROTO_SHORTHAND: &str = "function g() {\n  var __proto__ = { y: 1 };\n  var o = { __proto__ };\n  return Object.keys(o).join() + o.y;\n}\nconsole.log(g());\n";

#[test]
fn a_proto_shorthand_is_not_inlined_in_either_mode() {
    for extended in [true, false] {
        let alloc = Allocator::default();
        let (code, _) = untwist_testing::transform_report(
            &alloc,
            PROTO_SHORTHAND,
            &[untwist_deobfuscate::merge_object_assignments::boxed],
            PassOptions {
                extended,
                ..PassOptions::default()
            },
        );
        assert!(code.contains("__proto__ = { y: 1 }"), "{code}");
        untwist_testing::node::assert_node_agrees(PROTO_SHORTHAND, &code);
    }
}

#[test]
fn every_assignment_run_in_a_statement_list_folds_in_one_iteration() {
    let alloc = Allocator::default();
    let source = "function f() {\n  var a = {};\n  a.x = 1;\n  a.y = 2;\n  var b = {};\n  b.z = 3;\n  log(b, b);\n  var c = {};\n  c.w = 4;\n  return [a, a, c, c];\n}";
    let (code, report) = common::run_ctors_report(
        &alloc,
        source,
        &[untwist_deobfuscate::merge_object_assignments::boxed],
    );
    assert!(!code.contains(".x ="), "{code}");
    assert!(!code.contains(".z ="), "{code}");
    assert!(!code.contains(".w ="), "{code}");
    assert_eq!(report.iterations, 2, "{code}\n{:?}", report.per_pass);
}

#[test]
fn a_top_level_object_of_a_classic_script_stays_declared_in_the_default_lane() {
    let source = "const o = {};\no.a = 1;\nuse(o);";
    let alloc = Allocator::default();
    let (code, _) = untwist_testing::transform_report(
        &alloc,
        source,
        &[untwist_deobfuscate::merge_object_assignments::boxed],
        PassOptions::default(),
    );
    assert_eq!(code.trim(), "const o = { a: 1 };\nuse(o);");
}

fn run_literal_heads<'a>(alloc: &'a Allocator, source: &'a str) -> String {
    common::run_ctors(
        alloc,
        source,
        &[untwist_deobfuscate::merge_object_assignments::boxed_with_literal_heads],
    )
    .0
}

const HEADED: &str = "function f() {\n  const o = { a: \"x\" };\n  o.b = 1;\n  o.c = \"y\";\n  return o;\n}\nconsole.log(f());\n";

#[test]
fn the_default_pass_leaves_a_literal_that_already_has_keys_alone() {
    let alloc = Allocator::default();
    let (out, _) = run_with_notes(&alloc, HEADED);
    assert!(out.contains("o.b = 1;"), "{out}");
}

#[test]
fn the_literal_heads_pass_folds_assignments_into_a_literal_with_keys() {
    let alloc = Allocator::default();
    let out = run_literal_heads(&alloc, HEADED);
    assert!(!out.contains("o.b = 1;"), "{out}");
    assert!(out.contains("c: \"y\""), "{out}");
}

#[test]
fn a_head_with_an_accessor_keeps_its_assignments() {
    let alloc = Allocator::default();
    let source = HEADED.replacen("{ a: \"x\" }", "{ set b(v) {} }", 1);
    let out = run_literal_heads(&alloc, &source);
    assert!(out.contains("o.b = 1;"), "{out}");
}

#[test]
fn a_head_that_sets_the_prototype_keeps_its_assignments() {
    let alloc = Allocator::default();
    let source = HEADED.replacen("{ a: \"x\" }", "{ __proto__: p }", 1);
    let out = run_literal_heads(&alloc, &source);
    assert!(out.contains("o.b = 1;"), "{out}");
}

#[test]
fn the_unsafe_lane_refuses_a_symbol_member_that_is_not_a_well_known_symbol() {
    for name in ["prototype", "for", "keyFor", "length", "name", "dispose"] {
        let source = format!(
            "function f() {{\n  const obj = {{}};\n  obj.a = 1;\n  obj[Symbol.{name}] = function () {{\n    return 1;\n  }};\n  return obj;\n}}\nlog(f());"
        );
        let alloc = Allocator::default();
        let out = run_unsafe_lane(&alloc, &source);
        assert!(
            out.contains(&format!("obj[Symbol.{name}]")),
            "{name} -> {out}"
        );
    }
}
