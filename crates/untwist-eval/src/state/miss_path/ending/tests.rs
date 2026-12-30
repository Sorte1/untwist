use oxc_allocator::Allocator;
use oxc_ast::ast::{ForStatement, Statement};
use oxc_span::{SourceType, Span};
use oxc_syntax::scope::ScopeFlags;
use untwist_core::parse::parse_with;
use untwist_core::visit_js::{walk_js, VisitJs};

use super::{ending_loops, is_plain, Unit};
use crate::decode::{DecoderProgram, FnRef};

mod limits;

struct All(Vec<Span>);

impl<'a> VisitJs<'a> for All {
    untwist_core::hooks!(visit_for_statement);

    fn visit_for_statement(&mut self, it: &ForStatement<'a>) {
        self.0.push(it.span);
        walk_js::walk_for_statement(self, it);
    }
}

fn all_end(body: &str) -> bool {
    let source = format!("function f(s, k) {{ var i, j, c, n, r = '', t = []; {body} }}");
    all_loops_end(&source, true)
}

fn all_loops_end(source: &str, is_plain: bool) -> bool {
    let allocator = Allocator::default();
    let parsed = parse_with(&allocator, source, SourceType::cjs());
    assert!(parsed.diagnostics.is_empty(), "{source}");
    let Some(Statement::FunctionDeclaration(function)) = parsed.program.body.first() else {
        panic!("{source}");
    };
    let mut all = All(Vec::new());
    all.visit_function(function, ScopeFlags::Function);
    let ending = ending_loops(
        function,
        &Unit {
            decoder: "f",
            array: "A",
            is_plain,
        },
    );
    !all.0.is_empty() && all.0.iter().all(|span| ending.contains(span))
}

#[test]
fn the_loops_of_ordinary_decoders_end() {
    for body in [
        "for (i = 0x0; i < 0x100; i++) { t[i] = i; }",
        "for (i = 0; i < 0x1 * 0x200 + -0x100; ++i) { t[i] = k.charCodeAt(i % k['length']); }",
        "for (let q = 0; q < 9; q++) { let z = () => q; }",
        "for (var q = 0, m = 9; q < m; q++) { r += m; }",
        "var u = 'abc'; for (i = 0; i < u.length; i++) { r += u.charCodeAt(i); }",
        "var u = 'abc'; for (let q = 0, m = u.length; q < m; q++) { r += '%' + u.charCodeAt(q); }",
        "var u = String(s).replace(/=+$/, ''); for (let q = 0, c; c = u.charAt(q++); ) { r += c; }",
        "for (i = 0; i < 9; i++) { r += i; } for (i = 0; i < r.length; i++) {}",
        "var u; for (i = 0; i < 9; i++) {} var g = function () { var w = 'ab'; for (var e = 0; e < w.length; e++) {} };",
        "var u = r + s, v = u.slice(1); for (i = 0; i < v.length; i++) {}",
    ] {
        assert!(all_end(body), "{body}");
    }
}

#[test]
fn a_text_that_is_not_proven_a_string_does_not_end_a_loop() {
    for body in [
        "for (i = 0; i < s.length; i++) { s.charAt(i); }",
        "for (i = 0; c = s.charAt(i++); ) {}",
        "var u = k; for (i = 0; c = u.charAt(i++); ) {}",
        "var u; u = 'a'; for (i = 0; c = u.charAt(i++); ) {}",
        "var u = 'a'; u = k; for (i = 0; c = u.charAt(i++); ) {}",
        "var u = 'a'; u++; for (i = 0; c = u.charAt(i++); ) {}",
        "var u = 'a'; u -= 1; for (i = 0; c = u.charAt(i++); ) {}",
        "var u = 'a'; [u] = k; for (i = 0; c = u.charAt(i++); ) {}",
        "var u = 'a'; var g = function () { u = k; }; for (i = 0; c = u.charAt(i++); ) {}",
        "var u = 'a'; var g = function () { var u = 'b'; }; for (i = 0; c = u.charAt(i++); ) {}",
        "var u = 'a'; u.charAt = g; for (i = 0; c = u.charAt(i++); ) {}",
        "var u = 'a'; var g = function () { u.length = 9; }; for (i = 0; i < u.length; i++) {}",
        "var u = ['a']; for (i = 0; c = u.charAt(i++); ) {}",
        "var u = function () {}; for (i = 0; c = u.charAt(i++); ) {}",
        "var u = new String('a'); for (i = 0; c = u.charAt(i++); ) {}",
        "var u = v, v = u; for (i = 0; c = u.charAt(i++); ) {}",
        "var u = k.slice(1); for (i = 0; c = u.charAt(i++); ) {}",
        "var u = k + s; for (i = 0; c = u.charAt(i++); ) {}",
        "for (i = 0; c = w.charAt(i++); ) {}",
        "w = 'a'; for (i = 0; c = w.charAt(i++); ) {}",
        "var u = 'a'; for (i = 0; i < u.length; i++) { u += 'b'; }",
        "var u = 'a'; for (i = 0; c = u.charAt(i++); ) { u += c; }",
    ] {
        assert!(!all_end(body), "{body}");
    }
}

#[test]
fn a_second_write_to_the_counter_or_the_limit_does_not_end_a_loop() {
    for body in [
        "for (var q = 0, w = (q = -1 / 0); q < 9; q++) {}",
        "for (var q = 0, w = [q = -1 / 0]; q < 9; q++) {}",
        "for (let q = 0, w = (q = -1 / 0); q < 9; q++) {}",
        "for (i = 0, j = (i = -1 / 0); i < 9; i++) {}",
        "for (var q = 0, m = 9, w = (m = 1 / 0); q < m; q++) {}",
        "for (i = 0; i < 9; i++) { g(); } function g() { { let i; } i = 0; }",
        "for (i = 0; i < 9; i++) { g(); } function g() { { const i = 5; } i = 0; }",
        "for (i = 0; i < 9; i++) { g(); } function g() { try { g(); } catch (i) {} i = 0; }",
        "for (i = 0; i < 9; i++) { g(); } function g() { for (let i = 0; i < 1; i++) {} i = 0; }",
        "for (i = 0; i < 9; i++) { g(); } function g() { var i = 0; }",
        "for (i = 0; i < 9; i++) { new K(); } class K { x = (i = 0); }",
        "for (i = 0, n = 9; i < n; i++) { g(); } function g() { { let n; } n++; }",
        "var g = function () { for (i = 0; i < 9; i++) { h(); } }; function h() { i = 0; }",
        "for (s = 0; s < 9; s++) {}",
        "for (i = 0, n = 9; i < n; i++) { n++; }",
        "var u = 'a'; for (i = 0, n = u.length; i < n; i++) { n++; }",
        "var u = 'a'; for (i = 0; c = u.charAt(i++); ) { i = 0; }",
        "var u = 'a'; for (i = 0; c = u.charAt(i++); ) { g(); } function g() { i = 0; }",
        "var u = 'a'; for (i = 0; c = u.charAt(i); ) {}",
        "var u = 'a'; for (i = 0; c = u.indexOf(i++); ) {}",
    ] {
        assert!(!all_end(body), "{body}");
    }
}

#[test]
fn a_loop_whose_end_is_not_evident_is_not_said_to_end() {
    for body in [
        "for (;;) {}",
        "for (i = 0; ; i++) {}",
        "for (i = 0; i < 1e300; i++) {}",
        "for (i = 0; i < 4e9 * 4e9; i++) {}",
        "for (i = 0; i < 9; ) { i++; }",
        "for (i = 0; i < 9; i++) { i = 0; }",
        "for (i = 0; i < 9; i++) { var i = 0; }",
        "for (i = 0; i < 9; i--) {}",
        "for (i = k; i < 9; i++) {}",
        "for (i = -1 / 0; i < 9; i++) {}",
        "for (; i < 9; i++) {}",
        "for (i = 0; i < k; i++) {}",
        "for (i = 0; i < 9; i++) { g(); } function g() { i = 0; }",
        "for (i = 0; i < 9; i++) { g(); } var g = () => { i = 0; };",
        "for (i = 0; i < s.length; i++) { s += s.charAt(i); }",
        "for (i = 0; i < t.length; i++) { t.push(1); }",
        "for (i = 0; i < t.length; i++) { t.charAt(0); t.push(1); }",
        "for (i = 0; i < t.length; i++) { t.charAt(0); t[t.length] = 1; }",
        "for (i = 0, n = s.length; i < n; i++) { s.charAt(i); n++; }",
        "for (i = 0, n = 9; i < n; i++) { g(); } function g() { n++; }",
        "for (i = 0; c = s.charAt(i++); ) { i = 0; }",
        "for (i = 0; c = s.charAt(i++); ) { s += c; }",
        "for (i = 0; c = s.charAt(i++); ) { g(); } function g() { i = 0; }",
        "for (i = 0; c = s.charAt(i); ) {}",
        "for (i = 0; c = s.indexOf(i++); ) {}",
        "for (i = 0; i < 9; i++) { for (;;) {} }",
    ] {
        assert!(!all_end(body), "{body}");
    }
}

const DECODER: &str = "function f(a, b) { var l = A(); f = function (a, b) { a = a - 5; var d = l[a]; \
    if (f.init === undefined) { \
    var h = function (s) { var r = ''; for (var i = 0, c; c = s.charAt(i++); ) { r += c; } return decodeURIComponent(r); }; \
    var e = function (s, k) { var r = ''; s = h(s); for (var i = 0; i < s.length; i++) { r += k; } return r; }; \
    f.dec = e; f.memo = {}; f.init = true; } \
    var k = l[0], m = a + k, g = f.memo[m]; \
    if (!g) { d = f.dec(d, b); f.memo[m] = d; } else { d = g; } return d; }; return f(a, b); }";

fn edited(from: &str, to: &str) -> String {
    assert!(DECODER.contains(from), "{from}");
    DECODER.replacen(from, to, 1)
}

#[test]
fn the_loops_over_a_helpers_parameter_end_when_every_call_passes_a_text() {
    assert!(all_loops_end(DECODER, true));
    for (from, to) in [
        ("f.init = true;", "f.init = true; h('ab');"),
        ("f.init = true;", "f.init = true; var z = '' + h;"),
        ("f.dec = e;", "f['dec'] = e;"),
        ("var h = function (s)", "function h(s)"),
        ("a = a - 5;", "a = +a;"),
        (
            "f.memo = {};",
            "f.memo = {}; var z = function (p) { this.p = p; }; new z(f);",
        ),
    ] {
        let source = edited(from, to);
        assert!(all_loops_end(&source, true), "{source}");
    }
}

fn assert_none_end(edits: &[(&str, &str)]) {
    for (from, to) in edits {
        let source = edited(from, to);
        assert!(!all_loops_end(&source, true), "{source}");
    }
}

#[test]
fn a_helper_that_is_used_other_than_called_proves_nothing() {
    assert_none_end(&[
        ("f.init = true;", "h = b;"),
        ("f.init = true;", "var z = h;"),
        ("f.init = true;", "b(h);"),
        ("f.init = true;", "new h(b);"),
        ("f.init = true;", "h.call(0, b);"),
        ("f.init = true;", "h.apply(0, b);"),
        ("f.init = true;", "h.bind(0, b);"),
        ("f.init = true;", "h.x = b;"),
        ("f.init = true;", "h`a`;"),
        ("f.init = true;", "{ let h = b; }"),
        (
            "var h = function (s) {",
            "var h = function (s) { arguments[0] = b;",
        ),
        (
            "var h = function (s) {",
            "var h = function (s) { (() => { arguments[0] = b; })();",
        ),
        (
            "var h = function (s) {",
            "var h = function (s) { eval('s = b');",
        ),
        (
            "var h = function (s) {",
            "var h = function (s) { with (b) { s; }",
        ),
        ("var h = function (s) {", "var h = function* (s) {"),
        ("var h = function (s) {", "var h = async function (s) {"),
        (
            "var h = function (s) {",
            "var h = function z(s) { if (r) z(b);",
        ),
        ("var h = function (s) {", "var h = function (s = b) {"),
        ("var h = function (s) {", "var h = function (...s) {"),
        ("var h = function (s) {", "var h = function ([s]) {"),
        ("var h = function (s) {", "var h = function (s, s) {"),
        ("var h = function (s) {", "var h = (s) => {"),
    ]);
}

#[test]
fn a_call_that_does_not_pass_a_text_proves_nothing() {
    assert_none_end(&[
        ("f.init = true;", "h(b);"),
        ("f.init = true;", "h();"),
        ("f.init = true;", "h(...l);"),
        ("f.init = true;", "h(...l, 'a');"),
        ("f.init = true;", "h(['a']);"),
        ("a = a - 5;", ""),
        ("a = a - 5;", "if (b) { a = a - 5; }"),
        ("a = a - 5;", "a = a + 5;"),
        ("a = a - 5;", "a += 5;"),
        ("a = a - 5;", "a = a - 5; while (b) { a = b; }"),
        ("var d = l[a];", "var d = l[a]; if (b) { d = b; }"),
        (
            "var d = l[a];",
            "var d = l[a]; var z = function () { d = b; };",
        ),
        ("var d = l[a];", "var d = l[b];"),
        ("var d = l[a];", "var d = b;"),
        ("var d = l[a];", "l[a] = b; var d = l[a];"),
        ("var d = l[a];", "l.push(b); var d = l[a];"),
        ("var d = l[a];", "var o = l; var d = l[a];"),
        ("var l = A();", "var l = A(); l = b;"),
        ("d = f.dec(d, b);", "while (g) { d = f.dec(d, b); d = b; }"),
        ("s = h(s);", "s = h(s); s = k;"),
        ("s = h(s);", "s = h(s); s = [s];"),
        ("s = h(s);", "s = h(s); s.length = 9;"),
    ]);
    assert!(!all_loops_end(DECODER, false));
}

#[test]
fn a_helper_that_may_return_something_else_proves_nothing() {
    assert_none_end(&[
        (
            "return decodeURIComponent(r);",
            "if (r) { return decodeURIComponent(r); }",
        ),
        (
            "return decodeURIComponent(r);",
            "if (r) { return b; } return decodeURIComponent(r);",
        ),
        (
            "return decodeURIComponent(r);",
            "if (r) { return; } return decodeURIComponent(r);",
        ),
        ("return decodeURIComponent(r);", "return [r];"),
        ("return decodeURIComponent(r);", "return z(r);"),
    ]);
}

#[test]
fn a_helper_behind_a_property_that_may_be_reached_otherwise_proves_nothing() {
    assert_none_end(&[
        ("f.init = true;", "f.dec = b;"),
        ("f.init = true;", "var z = f.dec;"),
        ("f.init = true;", "f.dec.call(0, b);"),
        ("f.init = true;", "new f.dec(b);"),
        ("f.init = true;", "f[b](b);"),
        ("f.init = true;", "f[b] = b;"),
        ("f.init = true;", "f['d' + 'ec'] = b;"),
        ("f.init = true;", "var z = f; z.dec(b);"),
        ("f.init = true;", "var { dec: z } = f; z(b);"),
        ("f.init = true;", "({ dec: g } = f); g(b);"),
        ("f.init = true;", "var z = { ...f };"),
        ("f.init = true;", "Object.assign(f, b);"),
        ("f.init = true;", "class Z { x = f; }"),
        ("f.init = true;", "delete f.dec;"),
        ("f.init = true;", "f.dec += b;"),
        ("f.init = true;", "{ let f = b; }"),
    ]);
    let numbered = DECODER.replace("f.dec", "f['5x']");
    assert!(!all_loops_end(&numbered, true));
}

const LIST: &str =
    "function A() { var u = ['a', 'b']; A = function () { return u; }; return A(); }";

fn plain_unit(functions: &str) -> bool {
    let allocator = Allocator::default();
    let parsed = parse_with(&allocator, functions, SourceType::cjs());
    assert!(parsed.diagnostics.is_empty(), "{functions}");
    let mut named: Vec<FnRef<'_>> = Vec::new();
    let mut rotator = None;
    for statement in &parsed.program.body {
        match statement {
            Statement::FunctionDeclaration(function) => named.push(FnRef {
                name: function.id.as_ref().map_or("", |id| id.name.as_str()),
                function,
                strict: false,
            }),
            Statement::ExpressionStatement(it) => rotator = Some(&it.expression),
            _ => panic!("{functions}"),
        }
    }
    let string_array = named.remove(0);
    is_plain(&DecoderProgram {
        source_text: functions,
        string_array,
        decoders: named,
        rotator,
        strict: false,
        is_effect_free: true,
        loops_assumed_to_end: false,
    })
}

#[test]
fn a_unit_whose_array_holds_only_texts_is_plain() {
    let shorter = "function A() { var u = ['a']; return A = function () { return u; }, A(); }";
    let shortest = "function A() { const u = ['a']; return (A = function () { return u; })(); }";
    let rotator = "(function (g, n) { var l = g(); while (!![]) { try { var s = parseInt(f(1)); \
        if (s === n) break; else l['push'](l['shift']()); } catch (e) { l['push'](l['shift']()); } } })(A, 5);";
    for source in [
        format!("{LIST} {DECODER}"),
        format!("{shorter} {DECODER}"),
        format!("{shortest} {DECODER}"),
        format!("{LIST} {DECODER} {rotator}"),
    ] {
        assert!(plain_unit(&source), "{source}");
    }
}

#[test]
fn a_unit_whose_array_may_hold_something_else_is_not_plain() {
    let other = "function w(a) { var l = A(); return l[a]; }";
    for source in [
        format!("{} {DECODER}", LIST.replace("'b'", "b")),
        format!("{} {DECODER}", LIST.replace("'b'", "...b")),
        format!("{} {DECODER}", LIST.replace("'b'", "['b']")),
        format!(
            "{} {DECODER}",
            LIST.replace("A = function", "u[0] = b; A = function")
        ),
        format!(
            "{} {DECODER}",
            LIST.replace("{ return u; }", "{ u[0] = b; return u; }")
        ),
        format!(
            "{} {DECODER}",
            LIST.replace("{ return u; }", "{ return b; }")
        ),
        format!("{} {DECODER}", LIST.replace("return A();", "return b;")),
        format!(
            "{LIST} {}",
            edited("var d = l[a];", "A().push(b); var d = l[a];")
        ),
        format!(
            "{LIST} {}",
            edited("var d = l[a];", "l[0] = b; var d = l[a];")
        ),
        format!(
            "{LIST} {}",
            edited("var d = l[a];", "l.push(b); var d = l[a];")
        ),
        format!(
            "{LIST} {DECODER} {}",
            other.replace("return", "l[0] = b; return")
        ),
        format!(
            "{LIST} {DECODER} {}",
            other.replace("return", "f.dec = b; return")
        ),
        format!("{LIST} {DECODER} (function (g) {{ g().push(b); }})(A);"),
    ] {
        assert!(!plain_unit(&source), "{source}");
    }
    assert!(plain_unit(&format!("{LIST} {DECODER} {other}")));
}

fn named_helper(head: &str, call: &str) -> String {
    format!(
        "function f(a, b) {{ var l = A(); var h = {head} for (var i = 0, c; c = s.charAt(i++); ) {{}} }}; {call} }}"
    )
}

#[test]
fn a_helper_with_a_name_alone_needs_the_same_proof() {
    let plain = "function (s) {";
    assert!(all_loops_end(
        &named_helper(plain, "h(l[0]); h('a');"),
        true
    ));
    assert!(!all_loops_end(&named_helper(plain, "h(l[0]);"), false));
    for call in ["h(l[b]);", "h(...l, 'a');", "h(b);", "h();"] {
        assert!(!all_loops_end(&named_helper(plain, call), true), "{call}");
    }
    for head in [
        "function (s) { arguments[0] = b;",
        "function (s, s) {",
        "function* (s) {",
        "function (s) { eval('s = b');",
    ] {
        assert!(
            !all_loops_end(&named_helper(head, "h('a', b);"), true),
            "{head}"
        );
    }
}

#[test]
fn a_helper_behind_a_property_needs_a_unit_that_leaves_it_alone() {
    let source = edited("f.dec(d, b)", "f.dec('a', b)");
    assert!(all_loops_end(&source, true));
    assert!(!all_loops_end(&source, false));
}
