use oxc_allocator::Allocator;
use oxc_ast::ast::NumericLiteral;
use oxc_ast_visit::VisitJsMut;
use untwist_core::parse::parse_program;
use untwist_core::print::{pretty_codegen, print, PrintStyle};
use untwist_core::reflow::{print_placing, reflow_recorded};

fn placed(source: &str) -> String {
    let alloc = Allocator::default();
    let mut parsed = parse_program(&alloc, source);
    assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
    let expected = reflow_recorded(pretty_codegen(&parsed.program));
    let (code, record, _) = print_placing(&alloc, &mut parsed.program, None).finish(None);
    assert_eq!((&code, &record), (&expected.0, &expected.1), "{source}");
    code
}

fn compact(source: &str) -> String {
    let alloc = Allocator::default();
    print(&parse_program(&alloc, source).program, PrintStyle::Compact)
}

fn assert_spelled(source: &str, bound: &str, free: &str) {
    let code = placed(source);
    for (tag, number) in [("bound", bound), ("free", free)] {
        for (at, _) in code.match_indices(&format!("{tag}(")) {
            let rest = &code[at + tag.len() + 1..];
            assert!(rest.starts_with(&format!("{number})")), "{tag}: {code}");
        }
    }
}

const EVAL_BINDS: [&str; 20] = [
    "function f(s) { eval(s); bound(1e999); }",
    "function f(s) { bound(1e999); eval(s); }",
    "function f(s) { eval(s); return function () { bound(1e999); }; }",
    "function f(s) { eval(s); return function () { 'use strict'; bound(1e999); }; }",
    "function f(s) { eval(s); return class { a = bound(1e999); }; }",
    "function f(s) { eval(s); return (a = bound(1e999)) => bound(1e999); }",
    "function f(s) { if (s) { for (;;) { eval(s); } } bound(1e999); }",
    "function f(s) { return [eval(s), { [eval(s)]() {} }, bound(1e999)]; }",
    "function f(s) { ({ [eval(s)]() {} }); bound(1e999); }",
    "function f(s, a = eval(s), b = bound(1e999)) { bound(1e999); }",
    "function f(s, { [eval(s)]: a }) { bound(1e999); }",
    "var f = (s) => { eval(s); bound(1e999); };",
    "var f = (s) => [eval(s), bound(1e999)];",
    "var f = (s, a = eval(s)) => bound(1e999);",
    "var f = { m(s) { eval(s); bound(1e999); } };",
    "function* f(s) { (eval)(s); yield bound(1e999); }",
    "async function f(s) { eval(s)?.x; bound(1e999); }",
    "function f(s) { eval(...[s]); bound(1e999); }",
    "function f(eval, s) { eval(s); bound(1e999); }",
    "eval(s); bound(1e999); function f() { bound(1e999); }",
];

const EVAL_CANNOT_BIND: [&str; 16] = [
    "function f(s) { 'use strict'; eval(s); free(1e999); }",
    "function o() { 'use strict'; return function (s) { eval(s); free(1e999); }; }",
    "'use strict'; eval(s); free(1e999);",
    "eval(s); free(1e999); export {};",
    "function f(s) { return class { m() { eval(s); free(1e999); } }; }",
    "function f(s) { class A { [eval(s)]() {} a = eval(s); static { eval(s); } } free(1e999); }",
    "function f(s) { (0, eval)(s); free(1e999); }",
    "function f(s) { eval?.(s); free(1e999); }",
    "function f(s) { window.eval(s); free(1e999); }",
    "function f(s) { var e = eval; e(s); free(1e999); }",
    "function f(s) { new eval(s); free(1e999); }",
    "function f(s) { (function () { eval(s); })(); free(1e999); }",
    "function f(s) { (() => { eval(s); })(); free(1e999); }",
    "function f(s, a = () => free(1e999)) { eval(s); }",
    "function f(s, a = (() => eval(s))()) { free(1e999); }",
    "function g(s) { eval(s); } free(1e999); function f() { free(1e999); }",
];

#[test]
fn an_infinite_number_an_eval_may_shadow_is_spelled_as_a_division() {
    for source in EVAL_BINDS {
        assert_spelled(source, "1 / 0", "Infinity");
    }
}

#[test]
fn an_infinite_number_no_eval_can_shadow_keeps_its_name() {
    for source in EVAL_CANNOT_BIND {
        assert_spelled(source, "1 / 0", "Infinity");
    }
}

#[test]
fn only_the_numbers_in_reach_of_the_eval_change() {
    let code = placed(
        "function f(s) { eval(s); return [-1e999, { [1e999]: 1 }]; }\nfunction g() { return 1e999; }",
    );
    assert!(code.contains("[-(1 / 0), { [1 / 0]: 1 }]"), "{code}");
    assert!(code.contains("return Infinity;"), "{code}");
}

#[test]
fn control_a_binding_still_changes_every_number() {
    let code = placed("function f(s) { eval(s); }\nfunction g(Infinity) {}\nh(1e999);");
    assert!(code.contains("h(1 / 0)"), "{code}");
}

#[test]
fn control_an_eval_without_an_infinite_number_changes_nothing() {
    let source = "function f(s) {\n  eval(s);\n  return Infinity + 1 / 0;\n}";
    assert_eq!(placed(source).trim_end(), source);
}

#[test]
fn the_compact_print_keeps_its_division() {
    let code = compact("function f(s){eval(s);return 1e999}function g(){return 1e999}");
    assert_eq!(
        code,
        "function f(s){eval(s);return 1/0}function g(){return 1/0}"
    );
}

#[test]
fn a_guard_beside_such_an_eval_is_still_on_one_line() {
    let source = "function f(s) {
  eval(s);
  var guard = function () {
    var first = true;
    return function (c, fn) {
      var r = first ? function () {var q = 1e999;if (fn) {var x = fn.apply(c, arguments);fn = null;return x;}} : function () {};
      first = false;
      return r;
    };
  }();
}";
    let code = placed(source);
    assert!(
        code.contains("function () {var q = 1 / 0;if (fn)"),
        "{code}"
    );
}

const KEYS_IN_REACH: [(&str, &str); 14] = [
    ("({ 1e999: 1 });", "Infinity: 1"),
    ("({ 1e999: 1, a, b: 2 });", "Infinity: 1,\n    a,\n    b: 2"),
    (
        "({ a: { 1e999: { 1e999: 1 } } });",
        "Infinity: { Infinity: 1 }",
    ),
    ("({ __proto__: p, 1e999: 1 });", "Infinity: 1"),
    (
        "({ 2: 1, 1e999: 1, 1: 1 });",
        "2: 1,\n    Infinity: 1,\n    1: 1",
    ),
    (
        "({ 1e999: 1, 1e999: 2, Infinity: 3 });",
        "Infinity: 1,\n    Infinity: 2,\n    Infinity: 3",
    ),
    ("({ 1e999: function () {} });", "Infinity: function () {}"),
    ("({ [1e999]: 1 });", "[1 / 0]: 1"),
    ("({ 1e999() {} });", "Infinity() {}"),
    ("({ get 1e999() {} });", "get Infinity() {}"),
    ("(class { static 1e999 = 1; });", "static Infinity = 1"),
    ("(class { 1e999() {} });", "Infinity() {}"),
    (
        "var { 1e999: z, [1e999]: y } = o;",
        "Infinity: z, [1 / 0]: y",
    ),
    ("({ 1e999: z, [1e999]: y } = o);", "Infinity: z, [1 / 0]: y"),
];

fn squeezed(text: &str) -> String {
    text.split_whitespace().collect()
}

#[test]
fn a_key_in_reach_never_reads_the_binding() {
    for (statement, wanted) in KEYS_IN_REACH {
        for source in [
            format!("function f(s) {{ eval(s); {statement} }}"),
            format!("function f(Infinity) {{ {statement} }}"),
        ] {
            let code = placed(&source);
            assert!(squeezed(&code).contains(&squeezed(wanted)), "{code}");
            assert!(!code.contains("[Infinity]"), "{code}");
            assert!(!compact(&source).contains("[Infinity]"));
        }
    }
}

#[test]
fn a_key_out_of_reach_is_a_name_and_a_number_there_is_not_respelled() {
    let code = placed("function f(s) { eval(s); }\nh({ 1e999: 1 }, 1e999);");
    assert!(code.contains("h({ Infinity: 1 }, Infinity)"), "{code}");
}

#[test]
fn a_class_key_in_reach_and_a_key_in_its_value_are_respelled() {
    let code = placed(
        "function f(s) { eval(s); class A { [1e999] = { 1e999: 1 }; static [1e999]() {} } }",
    );
    assert!(code.contains("[1 / 0] = { Infinity: 1 }"), "{code}");
    assert!(code.contains("static [1 / 0]() {}"), "{code}");
}

const COMPACT_KEYS: [(&str, &str); 12] = [
    ("x={1e999(){}}", "x={Infinity(){}}"),
    ("x={get 1e999(){return 1}}", "x={get Infinity(){return 1}}"),
    ("x={async*1e999(){}}", "x={async*Infinity(){}}"),
    ("class A{1e999(){}}", "class A{Infinity(){}}"),
    (
        "class A{static get 1e999(){}}",
        "class A{static get Infinity(){}}",
    ),
    ("class A{1e999=1e999}", "class A{Infinity=1/0}"),
    ("class A{accessor 1e999=1}", "class A{accessor Infinity=1}"),
    ("var{1e999:z}=x", "var{Infinity:z}=x"),
    ("function f({1e999:z}){}", "function f({Infinity:z}){}"),
    ("({1e999:z}=x)", "({Infinity:z}=x)"),
    ("x={1e999:1}", "x={Infinity:1}"),
    ("x={[1e999](){}}", "x={[1/0](){}}"),
];

#[test]
fn the_compact_print_of_an_infinite_key_parses() {
    for (source, wanted) in COMPACT_KEYS {
        let code = compact(source);
        assert_eq!(code.trim_end_matches(';'), wanted);
        let alloc = Allocator::default();
        let parsed = parse_program(&alloc, &code);
        assert!(parsed.diagnostics.is_empty(), "{code}");
    }
}

const PLAIN_KEYS: [(&str, &str); 7] = [
    (
        "x = { ...{ b: 1 }, 1e999: 3, ...{ c: 1 }, 1e999: 2 };",
        "{ ...{ b: 1 }, Infinity: 3, ...{ c: 1 }, Infinity: 2 }",
    ),
    (
        "x = { ...b, 1e999() {}, ...c, 1e999: 2 };",
        "{ ...b, Infinity() {}, ...c, Infinity: 2 }",
    ),
    (
        "x = { ...b, 1e999: 3, ...c, [1e999]: 2 };",
        "{ ...b, Infinity: 3, ...c, [Infinity]: 2 }",
    ),
    (
        "x = { ...b, Infinity: 3, ...c, [1 / 0]: 2 };",
        "{ ...b, Infinity: 3, ...c, [1 / 0]: 2 }",
    ),
    (
        "x = { ...b, 1.5: 3, ...c, 1.5: 2 };",
        "{ ...b, 1.5: 3, ...c, 1.5: 2 }",
    ),
    (
        "x = { 1e999: { 2e308: 1 } };",
        "{ Infinity: { Infinity: 1 } }",
    ),
    ("x = { 1e999: Infinity };", "{ Infinity }"),
];

#[test]
fn a_plain_infinite_key_is_a_name_everywhere() {
    for (source, wanted) in PLAIN_KEYS {
        let code = placed(source);
        assert!(squeezed(&code).contains(&squeezed(wanted)), "{code}");
    }
}

#[test]
fn the_compact_text_of_a_key_is_the_text_of_its_print_parsed_again() {
    let rows = PLAIN_KEYS.iter().chain(COMPACT_KEYS.iter());
    let sources = rows
        .map(|(source, _)| *source)
        .filter(|source| !source.contains("[1e999]") && !source.contains("=1e999"));
    for source in sources {
        assert_eq!(compact(source), compact(&placed(source)), "{source}");
    }
}

struct Negated;

impl<'a> VisitJsMut<'a> for Negated {
    fn visit_numeric_literal(&mut self, it: &mut NumericLiteral<'a>) {
        it.value = -it.value;
        it.raw = None;
    }
}

#[test]
fn a_negative_infinite_key_a_pass_made_is_a_string() {
    let source = "x = { 1e999: 1, 1e999() {} }; class A { 1e999 = 1; }";
    for style in [PrintStyle::Pretty, PrintStyle::Compact] {
        let alloc = Allocator::default();
        let mut parsed = parse_program(&alloc, source);
        Negated.visit_program(&mut parsed.program);
        let code = print(&parsed.program, style);
        assert_eq!(code.matches("\"-Infinity\"").count(), 3, "{code}");
        let again = Allocator::default();
        assert!(
            parse_program(&again, &code).diagnostics.is_empty(),
            "{code}"
        );
    }
}
