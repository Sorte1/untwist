use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{mismatches, node_or_skip, script_mismatches, Mode};

const ROTATOR: &str = r#"(function (b, v) { const x = b(); function y(z, A) { return h(A - -46, z); } while (true) { try { const z = parseInt(y(1, -46)) / 1 + -parseInt(y(2, -45)) / 2 * (parseInt(y(3, -44)) / 3); if (z === v) { break; } else { x.push(x.shift()); } } catch (A) { x.push(x.shift()); } } })(f, -17);"#;
const ALIAS: &str = "const d = p;";
const ROTATED: &str = r#"function f() { const v = ["15kLm", "3abC", "8dEf"]; f = function () { return v; }; return f(); } function h(b, v) { const x = f(); const y = x[b - 0]; return y; }"#;
const STRINGS: &str = r#"function i() { const v = ["log", "same", "other", "done", "hello "]; i = function () { return v; }; return i(); } function p(b, v) { const x = i(); const y = x[b - 0]; return y; }"#;
const READER: &str =
    r#"function g(q) { if (p("0x1") === p("0x2")) { q(f, 4e3); } return d("0x4") + q; }"#;
const PRINT: &str = r#"console[p("0x0")](g("ada"), d("0x3"));"#;
const EARLY: &str = r#"try { g("early"); } catch (E) { console.log("early", E.name); }"#;
const EARLY_ONCE: &str = r#"if (typeof g === "function" && !globalThis.seen) { globalThis.seen = 1; try { g("early"); } catch (E) { console.log("early", E.name); } }"#;

fn program() -> String {
    [ROTATOR, ALIAS, ROTATED, STRINGS, READER, PRINT].join("\n")
}

fn changed(from: &str, to: &str) -> String {
    let source = program();
    assert!(source.contains(from), "{from}");
    source.replacen(from, &to.replace("EARLY", EARLY), 1)
}

fn led_by(statement: &str) -> String {
    format!("{}\n{}", statement.replace("EARLY", EARLY), program())
}

fn row(label: &str, source: String) -> (String, String) {
    (label.to_string(), source)
}

fn solved() -> Vec<(String, String)> {
    vec![
        row("alias-after-a-rotator", program()),
        row(
            "two-aliases",
            changed(ALIAS, "const d = p; const e = p;").replace("console[p(", "console[e("),
        ),
        row(
            "reader-behind-another-function",
            changed(
                PRINT,
                r#"function k(q) { return g(q) + "!"; } console[p("0x0")](k("ada"), d("0x3"));"#,
            ),
        ),
        row(
            "a-literal-before-the-alias",
            changed(ALIAS, "const w = 4; const d = p; console.log(w);"),
        ),
    ]
}

fn assigned_later() -> (String, String) {
    row("alias-assigned-later", changed(ALIAS, "let d; d = p;"))
}

fn read_too_early() -> Vec<(String, String)> {
    vec![
        row("before-the-rotator", led_by("EARLY")),
        row(
            "between-rotator-and-alias",
            changed(ALIAS, "EARLY const d = p;"),
        ),
        row(
            "in-the-rotator",
            changed("const x = b();", "const x = b(); EARLY"),
        ),
        row(
            "in-an-argument-of-the-rotator",
            changed("})(f, -17);", "})(f, -17, (() => { EARLY })());"),
        ),
        row(
            "in-the-other-decoder",
            changed("const y = x[b - 0];", "EARLY const y = x[b - 0];"),
        ),
        row(
            "in-the-other-array-function",
            changed(r#"const v = ["15kLm""#, r#"EARLY const v = ["15kLm""#),
        ),
        row(
            "var-alias-not-set-yet",
            changed("const x = b();", "const x = b(); console.log(typeof d);")
                .replace(ALIAS, "var d = p;"),
        ),
        row(
            "in-another-function-that-runs-first",
            led_by("(function () { EARLY })();"),
        ),
    ]
}

fn reached_through_a_built_in() -> Vec<(String, String)> {
    vec![
        row(
            "replaced-push",
            led_by("Array.prototype.push = function (w) { EARLY this[this.length] = w; return this.length; };"),
        ),
        row(
            "replaced-shift-of-the-array",
            changed(
                "return v; };",
                "return v; }; v.shift = function () { EARLY return Array.prototype.shift.call(this); };",
            ),
        ),
        row(
            "getter-in-the-array",
            changed(
                "return v; };",
                "return v; }; let z = v[0]; Object.defineProperty(v, 0, { configurable: true, enumerable: true, get() { EARLY return z; }, set(w) { z = w; } });",
            ),
        ),
        row(
            "proxy-for-the-array",
            changed(
                r#"["15kLm", "3abC", "8dEf"]"#,
                r#"new Proxy(["15kLm", "3abC", "8dEf"], { get(t, k) { if (k === "push") { EARLY } return t[k]; } })"#,
            ),
        ),
        row(
            "coerced-array-element",
            changed(r#""3abC""#, r#"{ toString() { EARLY return "3abC"; } }"#),
        ),
        row(
            "coerced-checksum",
            led_by("var w = { valueOf() { EARLY return -17; } };")
                .replace("})(f, -17);", "})(f, w);")
                .replace("z === v", "z == v"),
        ),
        row(
            "own-parse-int",
            changed(
                PRINT,
                r#"console[p("0x0")](g("ada"), d("0x3")); function parseInt(t) { EARLY return Number.parseInt(t); }"#,
            ),
        ),
    ]
}

fn through_the_global_object() -> Vec<(String, String)> {
    read_too_early()
        .into_iter()
        .chain(reached_through_a_built_in())
        .map(|(label, source)| {
            let unnamed = source.replace(r#"g("early")"#, r#"globalThis[["g"][0]]("early")"#);
            (label, unnamed)
        })
        .collect()
}

fn from_another_input() -> Vec<Vec<String>> {
    [
        "Array.prototype.push = function (w) { EARLY this[this.length] = w; return this.length; };",
        "var real = parseInt; globalThis.parseInt = function (t) { EARLY return real(t); };",
        r#"Object.defineProperty(Array.prototype, "shift", { get() { EARLY return function () { return this.splice(0, 1)[0]; }; } });"#,
    ]
    .iter()
    .map(|first| vec![first.replace("EARLY", EARLY_ONCE), program()])
    .collect()
}

fn options(unsafe_transforms: bool) -> Options {
    Options {
        unsafe_transforms,
        ..Options::default()
    }
}

fn code(source: &str, unsafe_transforms: bool) -> String {
    Pipeline::new(options(unsafe_transforms))
        .run(source)
        .code()
        .to_string()
}

fn codes(sources: &[String], unsafe_transforms: bool) -> Vec<String> {
    let sources: Vec<&str> = sources.iter().map(String::as_str).collect();
    Pipeline::new(Options {
        unpack: false,
        ..options(unsafe_transforms)
    })
    .run_many(&sources)
    .codes
}

#[test]
fn an_alias_after_the_rotator_of_another_array_is_decoded_in_both_lanes() {
    for (label, source) in solved() {
        for unsafe_transforms in [false, true] {
            let out = code(&source, unsafe_transforms);
            assert!(
                out.contains("\"done\""),
                "{label} {unsafe_transforms}:\n{out}"
            );
            assert!(
                !out.contains("15kLm"),
                "{label} {unsafe_transforms}:\n{out}"
            );
        }
    }
}

#[test]
fn an_alias_assigned_after_a_rotator_is_decoded_under_unsafe() {
    let (_, source) = assigned_later();
    let out = code(&source, true);
    assert!(!out.contains("15kLm"), "{out}");
}

#[test]
fn an_alias_that_may_be_read_before_its_declaration_stays() {
    for (label, source) in read_too_early()
        .into_iter()
        .chain(reached_through_a_built_in())
        .chain(through_the_global_object())
    {
        for unsafe_transforms in [false, true] {
            let out = code(&source, unsafe_transforms);
            assert!(
                out.contains("d = p;"),
                "{label} {unsafe_transforms}:\n{out}"
            );
        }
    }
}

#[test]
fn an_alias_another_input_can_have_read_early_stays() {
    for scripts in from_another_input() {
        for unsafe_transforms in [false, true] {
            let out = codes(&scripts, unsafe_transforms).join("\n");
            assert!(out.contains("d = p;"), "{unsafe_transforms}:\n{out}");
        }
    }
}

#[test]
fn an_alias_an_exported_function_reads_stays_in_the_default_lane_beside_an_import() {
    let source = format!(
        "import \"./other.mjs\";\n{}",
        changed("function g(q)", "export function g(q)")
    );
    let out = code(&source, false);
    assert!(out.contains("d = p;"), "{out}");
}

#[test]
fn an_alias_after_a_rotator_keeps_what_the_program_prints() {
    let Some(node) = node_or_skip() else {
        return;
    };
    let rows: Vec<(String, String)> = solved()
        .into_iter()
        .chain([assigned_later()])
        .chain(read_too_early())
        .chain(reached_through_a_built_in())
        .collect();
    let modes: [Mode<'_>; 2] = [
        ("default", &|source| code(source, false)),
        ("unsafe", &|source| code(source, true)),
    ];
    let scripts: Vec<Vec<String>> = from_another_input()
        .into_iter()
        .chain(
            through_the_global_object()
                .into_iter()
                .map(|(_, source)| vec![source]),
        )
        .collect();
    let mut wrong = mismatches(&node, &rows, &modes);
    for unsafe_transforms in [false, true] {
        wrong.extend(script_mismatches(&node, &scripts, &|scripts| {
            codes(scripts, unsafe_transforms)
        }));
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
