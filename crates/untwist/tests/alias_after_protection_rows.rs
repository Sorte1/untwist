use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{node_or_skip, script_mismatches};

const CONTROLLER: &str = "const NAME = function () { let i = true; return function (j, k) { const l = i ? function () { if (k) { const m = k.apply(j, arguments); k = null; return m; } } : function () {}; i = false; return l; }; }();";
const SOURCE_CHECK: &str = r#"const e = NAME(this, () => { if (e.bind().toString().indexOf("\n") !== -1) { return; } return e.toString().search("(((.+)+)+)+$").toString().constructor(e).search("(((.+)+)+)+$"); }); e();"#;
const LOCK: &str = r#"const c = NAME(this, function () {
  const j = typeof window !== "undefined" ? window : typeof process === "object" && typeof require === "function" && typeof global === "object" ? global : this;
  const k = new RegExp("[xyz]", "g");
  const l = "exxample.cyom".replace(k, "").split(";");
  let m; let n; let o; let p1;
  const q = (y, z, A) => { if (y.length != z) { return false; } for (let B = 0; B < z; B++) { for (let C = 0; C < A.length; C += 2) { if (B == A[C] && y.charCodeAt(B) != A[C + 1]) { return false; } } } return true; };
  const r = (y, z, A) => { return q(z, A, y); };
  for (let y in j) { if (q(y, 8, [7, 116, 5, 101, 3, 117, 0, 100])) { m = y; break; } }
  for (let z in j[m]) { if (r([5, 110, 0, 100], z, 6)) { n = z; break; } }
  for (let A in j[m]) { if (q(A, 8, [7, 110, 0, 108])) { o = A; break; } }
  if (!(n < "~")) { for (let B in j[m][o]) { if (q(B, 8, [7, 101, 0, 104])) { p1 = B; break; } } }
  if (!m || !j[m]) { return; }
  const u = j[m][n];
  const v = !!j[m][o] && j[m][o][p1];
  const w = u || v;
  if (!w) { return; }
  let x = false;
  for (let C = 0; C < l.length; C++) {
    const D = l[C];
    const E = D[0] === "." ? D.slice(1) : D;
    const F = w.length - E.length;
    const G = w.indexOf(E, F);
    const H = G !== -1 && G === F;
    if (H) { if (w.length == D.length || D.indexOf(".") === 0) { x = true; } }
  }
  if (!x) { const J = "abxout:blaynk".replace(k, ""); j[m][o] = J; }
}); c();"#;
const DEBUG_START: &str = r#"(function () { NAME(this, () => { const i = new RegExp("function *\\( *\\)"); const j = new RegExp("\\+\\+ *(?:[a-zA-Z_$][0-9a-zA-Z_$]*)", "i"); const k = a("init"); if (!i.test(k + "chain") || !j.test(k + "input")) { k("0"); } else { a(); } })(); })();"#;
const DEBUG: &str = r#"function a(i) { function j(k) { if (typeof k === "string") { const l = function () { while (true) {} }; return l(); } else if (("" + k / k).length !== 1 || k % 20 === 0) { debugger; } else { debugger; } j(++k); } try { if (i) { return j; } else { j(0); } } catch (k) {} }"#;
const ALIAS: &str = "const d = p;";
const STRINGS: &str = r#"function i() { const v = ["log", "same", "other", "done", "hello "]; i = function () { return v; }; return i(); } function p(b, v) { const x = i(); const y = x[b - 0]; return y; }"#;
const READER: &str = r#"function g(q) { return d("0x4") + q; }"#;
const PRINT: &str = r#"console[p("0x0")](g("ada"), d("0x3")); const kept = [e, c, a];"#;
const EARLY: &str = r#"try { g("early"); } catch (E) { console.log("early", E.name); }"#;
const INDIRECT: &str = r#"function h9(a, b) { try { globalThis.g("early"); } catch (E) { console.log("early", E.name); } return 0; }"#;
const CONSOLE: &str = r#"const cc = NAME(this, function () { const v1 = typeof window !== "undefined" ? window : typeof process === "object" && typeof require === "function" && typeof global === "object" ? global : this; const v4 = v1.console = v1.console || {}; const v5 = ["log", "warn", "info", "error", "exception", "table", "trace"]; for (let v6 = 0; v6 < v5.length; v6++) { const v7 = NAME.constructor.prototype.bind(NAME); const v8 = v5[v6]; const v9 = v4[v8] || v7; v7.__proto__ = NAME.bind(NAME); v7.toString = v9.toString.bind(v9); v4[v8] = v7; } }); cc();"#;
const HOST: &str =
    "globalThis.document = { domain: \"example.com\", location: { hostname: \"example.com\" } };";

fn protections() -> String {
    [
        CONTROLLER.replace("NAME", "f1"),
        SOURCE_CHECK.replace("NAME", "f1"),
        CONTROLLER.replace("NAME", "f2"),
        LOCK.replace("NAME", "f2"),
        CONTROLLER.replace("NAME", "f3"),
        DEBUG_START.replace("NAME", "f3"),
    ]
    .join("\n")
}

fn program() -> String {
    [protections().as_str(), ALIAS, DEBUG, STRINGS, READER, PRINT].join("\n")
}

fn changed(from: &str, to: &str) -> String {
    let source = program();
    assert!(source.contains(from), "{from}");
    source.replacen(from, &to.replace("EARLY", EARLY), 1)
}

fn row(label: &str, source: String) -> (String, String) {
    (label.to_string(), source)
}

fn getter_lock() -> String {
    changed(
        r#"const j = typeof window !== "undefined" ? window : typeof process === "object" && typeof require === "function" && typeof global === "object" ? global : this;"#,
        r#"const j1 = function () { let s; try { s = Function("return (function() {}.constructor(\"return this\")( ));")(); } catch (t) { s = window; } return s; }; const j = j1();"#,
    )
}

fn solved() -> Vec<(String, String)> {
    vec![
        row("all-protections", program()),
        row(
            "literal-between",
            changed(ALIAS, "const w9 = 4; const d = p;"),
        ),
    ]
}

fn called_by_a_protection() -> Vec<(String, String)> {
    vec![
        row(
            "reader-in-the-source-check",
            changed("if (e.bind()", "EARLY if (e.bind()"),
        ),
        row(
            "reader-in-the-lock",
            changed("let m; let n;", "EARLY let m; let n;"),
        ),
        row(
            "reader-in-the-debug-start",
            changed("const k = a(\"init\");", "EARLY const k = a(\"init\");"),
        ),
        row(
            "reader-in-the-debug-function",
            changed("try { if (i) {", "EARLY try { if (i) {"),
        ),
        row(
            "reader-in-a-controller",
            changed("let i = true;", "let i = true; EARLY"),
        ),
        row("reader-between", changed(ALIAS, "EARLY const d = p;")),
    ]
}

fn reached_by_key() -> Vec<(String, String)> {
    let in_lock = |code: &str| changed("let m; let n;", &format!("{code} let m; let n;"));
    vec![
        row(
            "unknown-key-is-called",
            in_lock("for (let y in j) { if (y.length == 1 && y.charCodeAt(0) == 103) { j[y](\"early\"); } }"),
        ),
        row(
            "called-through-a-local",
            in_lock("for (let y in j) { if (y.length == 1 && y.charCodeAt(0) == 103) { const h9 = j[y]; h9(\"early\"); } }"),
        ),
        row(
            "passed-to-replace",
            in_lock("for (let y in j) { if (y.length == 1 && y.charCodeAt(0) == 103) { \"x\".replace(\"x\", j[y]); } }"),
        ),
        row(
            "passed-through-a-parameter",
            in_lock("const t9 = (y) => { return y; }; for (let y in j) { if (y.length == 1 && y.charCodeAt(0) == 103) { \"x\".replace(\"x\", t9(j[y])); } }"),
        ),
        row(
            "stored-as-a-conversion",
            in_lock("for (let y in j) { if (y.length == 1 && y.charCodeAt(0) == 103) { const s9 = [1]; s9.toString = j[y]; const t9 = \"\" + s9; } }"),
        ),
        row(
            "passed-inside-an-array",
            in_lock("for (let y in j) { if (y.length == 1 && y.charCodeAt(0) == 103) { const s9 = [j[y]]; \"x\".replace(\"x\", s9[0]); } }"),
        ),
        row(
            "named-by-a-global-method",
            in_lock("j.indexOf(\"early\", 1);")
                .replace("function g(q)", "function indexOf(q)")
                .replace("g(\"ada\")", "indexOf(\"ada\")"),
        ),
        row(
            "named-by-a-conversion",
            in_lock("const t9 = \"\" + j;")
                .replace("function g(q)", "function toString(q)")
                .replace("g(\"ada\")", "toString(\"ada\")"),
        ),
        row(
            "tagged-by-a-key",
            in_lock("for (let y in j) { if (y.length == 1 && y.charCodeAt(0) == 103) { j[y]`early`; } }"),
        ),
        row(
            "a-spread-argument",
            in_lock("const s9 = [\"x\"]; \"x\".replace(...s9);"),
        ),
    ]
}

fn reached_by_text() -> Vec<(String, String)> {
    vec![
        row(
            "text-in-the-lock",
            changed("let m; let n;", "Function(\"g('early')\")(); let m; let n;"),
        ),
        row("a-text-getter", getter_lock()),
        row(
            "text-in-the-getter",
            getter_lock().replace("constructor(\\\"return this\\\")( ))", "constructor(\\\"g(1);return this\\\")( ))"),
        ),
        row(
            "eval-in-the-lock",
            changed("let m; let n;", "(0, eval)(\"g('early')\"); let m; let n;"),
        ),
        row(
            "text-between",
            changed(ALIAS, "try { Function(\"g('early')\")(); } catch (E) { console.log(E.name); } const d = p;"),
        ),
    ]
}

fn setters_and_handlers() -> Vec<(String, String)> {
    vec![
        row(
            "accessor-before",
            format!("Object.defineProperty(globalThis, \"document\", {{ configurable: true, enumerable: true, get() {{ g(1); }} }});\n{}", program()),
        ),
        row(
            "patched-split-before",
            format!("String.prototype.split = function () {{ g(1); }};\n{}", program()),
        ),
        row(
            "controller-replaced",
            changed("const f2 = function", "let f2 = function")
                .replace("const c = f2(", "f2 = function (x, y) { g(1); return y; }; const c = f2("),
        ),
    ]
}

fn console_program(before: &str) -> String {
    [
        INDIRECT
            .replace("console.log(\"early\", E.name)", "globalThis.seen = E.name")
            .as_str(),
        before,
        CONTROLLER.replace("NAME", "f4").as_str(),
        CONSOLE.replace("NAME", "f4").as_str(),
        ALIAS,
        STRINGS,
        READER,
        r#"globalThis.said = [p("0x4"), g("ada"), d("0x3")]; const kept = [cc];"#,
    ]
    .join("\n")
}

fn held_by_a_console() -> Vec<(String, String)> {
    [
        (
            "console-method",
            "var console = { log: { toString: { bind: h9 } } };",
        ),
        (
            "console-through-a-name",
            "const o9 = { bind: h9 }; var console = { log: { toString: o9 } };",
        ),
        (
            "console-other-method",
            "var console = { log: 1, trace: { toString: { bind: h9 } } };",
        ),
        (
            "console-in-place",
            "var console = { log: { toString: { bind: function () { return h9(); } } } };",
        ),
        (
            "console-array",
            "var console = { log: { toString: { bind: [h9][0] } } };",
        ),
    ]
    .into_iter()
    .map(|(label, before)| row(label, console_program(before)))
    .collect()
}

fn held_by_an_object() -> Vec<(String, String)> {
    [
        ("object-method-by-name", "var document = { domain: { length: 11, indexOf: h9 } };"),
        ("object-under-location", "var document = { location: { hostname: { length: 11, indexOf: h9 } } };"),
        ("object-deeper-host", "var document = { domain: 0, location: { hostname: { length: 11, indexOf: h9 }, other: [1, { a: h9 }] } };"),
        ("object-in-an-array", "const o9 = [{ length: 11, indexOf: h9 }]; var document = { domain: o9[0] };"),
        ("array-with-a-method", "var document = { domain: [h9] };"),
        ("object-through-a-name", "const o9 = { length: 11, indexOf: h9 }; var document = { domain: o9 };"),
        ("object-through-two-names", "const o8 = h9; const o9 = { length: 11, indexOf: o8 }; var document = { domain: o9 };"),
        ("object-with-a-method", "var document = { domain: { length: 11, indexOf(a, b) { return h9(a, b); } } };"),
        ("object-with-a-function", "var document = { domain: { length: 11, indexOf: function (a, b) { return h9(a, b); } } };"),
        ("object-with-an-arrow", "var document = { domain: { length: 11, indexOf: (a, b) => h9(a, b) } };"),
        ("object-with-a-getter", "var document = { get domain() { h9(); return \"example.com\"; } };"),
        ("object-with-a-conversion", "var document = { domain: { length: { valueOf: h9 }, indexOf: h9 } };"),
        (
            "object-as-the-window",
            "var window = { document: { domain: { length: 11, indexOf: h9 } } };",
        ),
        (
            "object-as-the-global",
            "var global = { document: { domain: { length: 11, indexOf: h9 } } };",
        ),
        ("class-with-static-members", "var document = class { static domain = { length: 11, indexOf: h9 }; };"),
        ("class-with-a-static-method", "class C9 { static indexOf(a, b) { return h9(a, b); } } var document = { domain: C9 };"),
    ]
    .into_iter()
    .map(|(label, before)| row(label, format!("{INDIRECT}\n{before}\n{}", program())))
    .collect()
}

fn kept() -> Vec<(String, String)> {
    called_by_a_protection()
        .into_iter()
        .chain(reached_by_key())
        .chain(reached_by_text())
        .chain(setters_and_handlers())
        .chain(held_by_an_object())
        .chain(held_by_a_console())
        .collect()
}

fn codes(sources: &[String], unsafe_transforms: bool) -> Vec<String> {
    let sources: Vec<&str> = sources.iter().map(String::as_str).collect();
    Pipeline::new(Options {
        unsafe_transforms,
        unpack: false,
        ..Options::default()
    })
    .run_many(&sources)
    .codes
}

fn code(source: &str, unsafe_transforms: bool) -> String {
    codes(&[source.to_string()], unsafe_transforms).join("\n")
}

#[test]
fn an_alias_after_protections_that_reach_no_reader_is_decoded_under_unsafe() {
    for (label, source) in solved() {
        let out = code(&source, true);
        assert!(!out.contains("d = p;"), "{label}:\n{out}");
        assert!(out.contains("\"done\""), "{label}:\n{out}");
    }
}

#[test]
fn an_alias_after_protections_stays_in_the_default_lane() {
    for (label, source) in solved() {
        let out = code(&source, false);
        assert!(out.contains("d = p;"), "{label}:\n{out}");
    }
}

#[test]
fn an_alias_a_protection_may_read_early_stays() {
    let lost: Vec<String> = kept()
        .into_iter()
        .flat_map(|(label, source)| {
            [false, true]
                .into_iter()
                .filter(|lane| !code(&source, *lane).contains("d = p;"))
                .map(|lane| format!("{label} unsafe={lane}"))
                .collect::<Vec<_>>()
        })
        .collect();
    assert!(lost.is_empty(), "{lost:#?}");
}

#[test]
fn an_alias_another_input_can_reach_stays() {
    let first =
        "var later = 1; for (const k in globalThis) { if (k === \"g\") { globalThis[k](1); } }";
    let out = codes(&[first.to_string(), program()], true).join("\n");
    assert!(out.contains("d = p;"), "{out}");
}

#[test]
fn an_alias_after_protections_keeps_what_the_program_prints() {
    let Some(node) = node_or_skip() else {
        return;
    };
    let scripts: Vec<Vec<String>> = solved()
        .into_iter()
        .chain(called_by_a_protection())
        .chain(held_by_an_object())
        .map(|(_, source)| vec![HOST.to_string(), source])
        .collect();
    let mut wrong = Vec::new();
    for unsafe_transforms in [false, true] {
        wrong.extend(script_mismatches(&node, &scripts, &|scripts| {
            let mut out = vec![scripts[0].clone()];
            out.extend(codes(&scripts[1..], unsafe_transforms));
            out
        }));
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
