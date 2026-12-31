use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{node_or_skip, script_mismatches};

const DEBUG: &str = r#"function a(i) { function j(k) { if (typeof k === "string") { const l = function () { while (true) {} }; return l(); } else if (("" + k / k).length !== 1 || k % 20 === 0) { debugger; } else { debugger; } j(++k); } try { if (i) { return j; } else { j(0); } } catch (k) {} }"#;
const START: &str = r#"(function () { const j = typeof window !== "undefined" ? window : typeof process === "object" && typeof require === "function" && typeof global === "object" ? global : this; j.setInterval(a, 4e3); })();"#;
const WORKER_START: &str = r#"(function () { const j = typeof global === "object" ? global : this; j.setInterval(a, 4e3); })();"#;
const ALIAS: &str = "const d = p;";
const STRINGS: &str = r#"function i() { const v = ["log", "same", "other", "done", "hello "]; i = function () { return v; }; return i(); } function p(b, v) { const x = i(); const y = x[b - 0]; return y; }"#;
const READER: &str = r#"function g(q) { return d("0x4") + q; }"#;
const PRINT: &str = r#"console[p("0x0")](g("ada"), d("0x3")); const kept = [a];"#;
const EXIT: &str = "process.exit(0);";
const EARLY: &str = r#"try { g("early"); } catch (E) { console.log("early", E.name); }"#;

fn program() -> String {
    [DEBUG, START, ALIAS, STRINGS, READER, PRINT, EXIT].join("\n")
}

fn changed(from: &str, to: &str) -> String {
    let source = program();
    assert!(source.contains(from), "{from}");
    source.replacen(from, &to.replace("EARLY", EARLY), 1)
}

fn row(label: &str, source: String) -> (String, String) {
    (label.to_string(), source)
}

fn solved() -> Vec<(String, String)> {
    vec![
        row("one-interval", program()),
        row(
            "two-intervals",
            changed(START, &format!("{START}\n{START}")),
        ),
        row("worker-interval", changed(START, WORKER_START)),
        row(
            "protection-declared-last",
            format!("{}\n{DEBUG}", program().replacen(DEBUG, "", 1)),
        ),
    ]
}

fn read_early() -> Vec<(String, String)> {
    let calls_at_once = "globalThis.g(\"early\")";
    vec![
        row(
            "reader-in-the-interval",
            changed("j.setInterval(a, 4e3);", "EARLY j.setInterval(a, 4e3);"),
        ),
        row(
            "reader-in-the-debug-function",
            changed("try { if (i) {", "EARLY try { if (i) {"),
        ),
        row(
            "reader-as-the-delay",
            changed(
                "j.setInterval(a, 4e3);",
                "try { j.setInterval(a, g(\"early\")); } catch (E) { console.log(\"early\", E.name); }",
            ),
        ),
        row("reader-between", changed(ALIAS, "EARLY const d = p;")),
        row(
            "timer-declared-by-the-program",
            format!(
                "function setInterval(x, y) {{ try {{ {calls_at_once}; }} catch (E) {{ console.log(\"early\", E.name); }} }}\n{}",
                program()
            ),
        ),
        row(
            "timer-declared-as-a-variable",
            format!(
                "var setInterval = function (x, y) {{ try {{ {calls_at_once}; }} catch (E) {{ console.log(\"early\", E.name); }} }};\n{}",
                program()
            ),
        ),
        row(
            "timer-replaced-before",
            format!(
                "globalThis.setInterval = function (x, y) {{ try {{ {calls_at_once}; }} catch (E) {{ console.log(\"early\", E.name); }} }};\n{}",
                program()
            ),
        ),
        row(
            "window-of-the-program",
            format!(
                "var window = {{ setInterval(x, y) {{ try {{ {calls_at_once}; }} catch (E) {{ console.log(\"early\", E.name); }} }} }};\n{}",
                program()
            ),
        ),
        row(
            "protection-replaced",
            changed(START, &format!("a = g;\n{START}")),
        ),
    ]
}

fn read_through_the_global_object() -> Vec<(String, String)> {
    let early =
        |call: &str| format!("try {{ {call}; }} catch (E) {{ console.log(\"early\", E.name); }}");
    let in_the_interval = |call: &str| {
        changed(
            "j.setInterval(a, 4e3);",
            &format!("{} j.setInterval(a, 4e3);", early(call)),
        )
    };
    vec![
        row("by-name", in_the_interval("j.g(\"early\")")),
        row("by-key", in_the_interval("j[[\"g\"][0]](\"early\")")),
        row(
            "in-an-argument",
            in_the_interval("j.setInterval(a, j.g(\"early\"))"),
        ),
        row(
            "in-place-of-the-timer",
            changed("j.setInterval(a, 4e3);", &early("j.g(a, 4e3)")),
        ),
        row(
            "in-the-debug-function",
            changed(
                "try { if (i) {",
                &format!("{} try {{ if (i) {{", early("globalThis.g(\"early\")")),
            ),
        ),
    ]
}

fn timer_replaced_by_a_lock() -> Vec<(String, String)> {
    const CONTROLLER: &str = r#"const f2 = function () { let i = true; return function (j, k) { const l = i ? function () { if (k) { const m = k.apply(j, arguments); k = null; return m; } } : function () {}; i = false; return l; }; }();"#;
    let lock = |store: &str| {
        format!(
            r#"const c = f2(this, function () {{ const j = typeof window !== "undefined" ? window : typeof process === "object" && typeof require === "function" && typeof global === "object" ? global : this; let m; for (let y in j) {{ m = y; break; }} for (let z in j[m]) {{ break; }} const k = ["setInterval"][0]; {store} }}); c();"#
        )
    };
    [
        ("a-built-in", "j[k] = [].toString;", "join"),
        ("a-named-built-in", "const n = [].toString; j[k] = n;", "join"),
        ("a-built-in-by-key", "j[k] = [][\"toString\"];", "join"),
        (
            "a-built-in-by-unknown-key",
            "const n = [\"toString\"][0]; j[k] = [][n];",
            "join",
        ),
        ("a-built-in-in-a-list", "const n = [[].toString]; j[k] = n[0];", "join"),
        (
            "a-built-in-written-later",
            "let n = \"a\".slice(0); n = [].toString; j[k] = n;",
            "join",
        ),
    ]
    .into_iter()
    .map(|(label, store, called)| {
        row(
            label,
            changed(START, &format!("{CONTROLLER}\n{}\n{START}", lock(store)))
                .replace(
                    READER,
                    &format!("function {called}(q) {{ return d(\"0x4\") + q; }} function g(q) {{ return {called}(q); }}"),
                )
                .replace("kept = [a]", "kept = [a, c]"),
        )
    })
    .collect()
}

fn other_callbacks() -> Vec<(String, String)> {
    vec![
        row(
            "interval-of-the-reader",
            changed("j.setInterval(a, 4e3);", "j.setInterval(g, 4e3);"),
        ),
        row(
            "timer-under-a-key",
            changed("j.setInterval(a, 4e3);", "j[kept0](a, 4e3);").replace(
                DEBUG,
                &format!("const kept0 = [\"setInterval\"][0];\n{DEBUG}"),
            ),
        ),
    ]
}

fn used_as_a_value() -> Vec<(String, String)> {
    [
        (
            "stored",
            "globalThis.o9 = d; console.log(globalThis.o9(\"0x3\"));",
        ),
        (
            "compared",
            "console.log(d === globalThis.o9, d !== undefined);",
        ),
        ("stringified", "console.log((\"\" + d).length > 9);"),
        (
            "passed-out",
            "console.log([\"0x1\", \"0x3\"].map((x) => [x].map(d)[0]).join());",
        ),
        (
            "called-later",
            "const o9 = [d]; console.log(o9[0](\"0x2\"));",
        ),
        (
            "in-a-live-branch",
            "if (d(\"0x1\") === \"same\") { const o9 = [d]; console.log(o9[0](\"0x2\")); }",
        ),
    ]
    .into_iter()
    .map(|(label, code)| row(label, changed(EXIT, &format!("{code}\n{EXIT}"))))
    .collect()
}

fn used_in_a_dead_branch() -> (String, String) {
    row(
        "in-a-dead-branch",
        changed(
            EXIT,
            &format!(
                "if (d(\"0x1\") === d(\"0x2\")) {{ const o9 = [d]; console.log(o9[0](\"0x2\")); }}\n{EXIT}"
            ),
        ),
    )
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
fn an_alias_after_a_debug_protection_interval_is_decoded_under_unsafe() {
    for (label, source) in solved().into_iter().chain([used_in_a_dead_branch()]) {
        let out = code(&source, true);
        assert!(!out.contains("d = p;"), "{label}:\n{out}");
        assert!(!out.contains("function p("), "{label}:\n{out}");
        assert!(out.contains("\"done\""), "{label}:\n{out}");
    }
}

#[test]
fn an_alias_after_a_debug_protection_interval_stays_in_the_default_lane() {
    for (label, source) in solved().into_iter().chain([used_in_a_dead_branch()]) {
        let out = code(&source, false);
        assert!(out.contains("d = p;"), "{label}:\n{out}");
    }
}

#[test]
fn an_alias_that_code_before_it_may_read_stays() {
    let lost: Vec<String> = read_early()
        .into_iter()
        .chain(read_through_the_global_object())
        .chain(timer_replaced_by_a_lock())
        .chain(other_callbacks())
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
fn a_decoder_that_live_code_uses_as_a_value_stays() {
    for (label, source) in used_as_a_value() {
        let out = code(&source, true);
        assert!(out.contains("function p("), "{label}:\n{out}");
    }
}

#[test]
fn an_alias_another_input_can_reach_stays() {
    let first = "globalThis.setInterval = function () { globalThis.g(\"early\"); };";
    let out = codes(&[first.to_string(), program()], true).join("\n");
    assert!(out.contains("d = p;"), "{out}");
}

#[test]
fn an_alias_after_an_interval_keeps_what_the_program_prints() {
    let Some(node) = node_or_skip() else {
        return;
    };
    let scripts: Vec<Vec<String>> = solved()
        .into_iter()
        .chain(read_early())
        .chain(read_through_the_global_object())
        .chain(timer_replaced_by_a_lock())
        .chain(other_callbacks())
        .chain(used_as_a_value())
        .chain([used_in_a_dead_branch()])
        .map(|(_, source)| vec![source])
        .collect();
    let mut wrong = Vec::new();
    for unsafe_transforms in [false, true] {
        wrong.extend(script_mismatches(&node, &scripts, &|scripts| {
            codes(scripts, unsafe_transforms)
        }));
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
