use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{self, node_or_skip};

const OPQ: &str = "var k = +globalThis.NaN & 7;";

const NAMES: [&str; 4] = ["isNaN", "isFinite", "parseInt", "parseFloat"];

const PATCHES: [&str; 18] = [
    "globalThis.@ = 5;",
    "globalThis[\"@\"] = 5;",
    "const n = \"@\"; globalThis[n] = 5;",
    "const n = \"@\"; globalThis[n] &&= 5;",
    "const n = \"@\"; globalThis[n]++;",
    "const n = \"@\"; delete globalThis[n];",
    "const n = \"@\"; [globalThis[n]] = [5];",
    "const n = \"@\"; ({ a: globalThis[n] } = { a: 5 });",
    "const n = \"@\"; for (globalThis[n] of [5]);",
    "@ = 5;",
    "@ += 5;",
    "[@] = [5];",
    "Object.defineProperty(globalThis, \"@\", { value: 5 });",
    "Object.assign(globalThis, { @: 5 });",
    "Reflect.set(globalThis, \"@\", 5);",
    "const root = globalThis; root[\"@\"] = 5;",
    "(function () { this[\"@\"] = 5; })();",
    "(0, eval)(\"@ = 5\");",
];

const READS: [&str; 3] = [
    "(k ^ 0 || @)(\"7\")",
    "(k ^ 0 || globalThis.@)(\"7\")",
    "((c) => (k ^ 0 || c)(\"7\"))(@)",
];

fn default_lane(source: &str) -> String {
    Pipeline::new(Options::default())
        .run(source)
        .code()
        .to_string()
}

fn printed(body: &str) -> String {
    format!("try {{ console.log({body}); }} catch (e) {{ console.log(e.message); }}")
}

fn local(body: &str) -> String {
    format!("(() => {{ {OPQ} {body} }})();")
}

fn node_equal(rows: &[(String, String)]) {
    let Some(node) = node_or_skip() else {
        return;
    };
    let wrong = node_rows::mismatches(&node, rows, &[("default", &default_lane)]);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn an_unpatched_global_function_folds_in_the_default_lane() {
    let mut rows = Vec::new();
    for name in NAMES {
        let [direct, ..] = READS;
        let source = local(&printed(&direct.replace('@', name)));
        let code = default_lane(&source);
        assert!(!code.contains("k ^ 0"), "{source}\n{code}");
        rows.push((format!("{name}.js"), source));
    }
    let every_read = READS.map(printed).join(" ");
    rows.extend(NAMES.map(|name| {
        let source = local(&every_read.replace('@', name));
        (format!("{name}-every-read.js"), source)
    }));
    node_equal(&rows);
}

#[test]
fn a_patched_global_function_keeps_the_printed_read_in_the_default_lane() {
    let every_read = READS.map(printed).join(" ");
    let mut rows = Vec::new();
    for patch in PATCHES {
        let blocks = NAMES.map(|name| local(&format!("{patch} {every_read}").replace('@', name)));
        let source = blocks.join("\n");
        let code = default_lane(&source);
        assert_eq!(
            code.matches("k ^ 0").count(),
            READS.len() * NAMES.len(),
            "{source}\n{code}"
        );
        rows.push((format!("patched-{}.js", rows.len()), source));
    }
    node_equal(&rows);
}

#[test]
fn a_function_made_by_a_patched_or_running_maker_prints_like_node() {
    let rows: Vec<_> = [
        "const f = Function(\"return 7\"); @",
        "const f = new Function(\"return 7\"); @",
        "globalThis.Function = () => 5; const f = Function(\"return 7\"); @",
        "const n = \"Function\"; globalThis[n] = () => 5; const f = globalThis[n](\"return 7\"); @",
        "const f = Function(\"isNaN = 5\"); f(); const g = isNaN; try { (k ^ 0 || g)(1); } catch (e) { console.log(e.message); }",
    ]
    .iter()
    .map(|body| {
        let call = "try { console.log((k ^ 0 || f)()); } catch (e) { console.log(e.message); }";
        ("maker.js".to_string(), local(&body.replace('@', call)))
    })
    .collect();
    for (_, source) in &rows {
        assert!(default_lane(source).contains("k ^ 0"), "{source}");
    }
    node_equal(&rows);
}

#[test]
fn a_labelled_function_that_runs_before_its_helpers_prints_like_node() {
    let rows: Vec<_> = [
        "try { early(); } catch (e) { console.log(e.message); } a: function early() { console.log((k ^ 0 || h)(1)); } const h = (c) => c + 1; early();",
        "let f; try { early(); } catch (e) { console.log(e.message); } a: b: function early() { console.log((k ^ 0 || f)(1)); } f = (c) => c + 1; early();",
        "const h = (c) => (k ^ 0 || c)(1); early(); a: function early() { try { h(late); } catch (e) { console.log(e.message); } } const late = isNaN;",
        "try { (k ^ 0 || g)(1); } catch (e) { console.log(e.message); } { a: function g() { console.log(\"g\"); } }",
        "let g = 5; { a: function g() { console.log(\"g\"); } } try { (k ^ 0 || g)(1); } catch (e) { console.log(e.message); }",
    ]
    .iter()
    .map(|body| ("labelled.js".to_string(), local(body)))
    .collect();
    node_equal(&rows);
}

const TRUSTED: [(&str, &str); 10] = [
    ("Array", "(k ^ 0 || Array)(2)"),
    ("Boolean", "(k ^ 0 || Boolean)(2)"),
    ("Error", "(k ^ 0 || Error)(\"m\").message"),
    ("TypeError", "(k ^ 0 || TypeError)(\"m\").message"),
    ("Symbol", "(k ^ 0 || Symbol)(\"m\").description"),
    ("Date", "typeof (k ^ 0 || Date)()"),
    ("RegExp", "(k ^ 0 || RegExp)(\"m\").source"),
    ("Reflect", "(k ^ 0 || Reflect.has)({ a: 1 }, \"a\")"),
    ("Object", "(k ^ 0 || Object.keys)({ a: 1 }).length"),
    ("String", "(k ^ 0 || String.fromCharCode)(65)"),
];

const BARE_PATCHES: [&str; 8] = [
    "@ = 5;",
    "({ @ } = { @: 5 });",
    "[@] = [5];",
    "for (@ of [5]);",
    "for (@ in { a: 1 });",
    "@++;",
    "@ &&= 5;",
    "delete globalThis.@;",
];

#[test]
fn every_global_the_callee_proof_trusts_is_judged_by_the_built_ins_check() {
    let mut rows = Vec::new();
    for (name, read) in TRUSTED {
        for patch in BARE_PATCHES {
            let source = local(&format!("{} {}", patch.replace('@', name), printed(read)));
            let code = default_lane(&source);
            assert!(code.contains("k ^ 0"), "{source}\n{code}");
            rows.push((format!("{name}-bare.js"), source));
        }
    }
    node_equal(&rows);
}

#[test]
fn a_deleted_or_replaced_member_keeps_the_printed_read() {
    let mut rows = Vec::new();
    for (member, read) in [
        ("Reflect.has", "(k ^ 0 || Reflect.has)({}, \"a\")"),
        ("Object.freeze", "(k ^ 0 || Object.freeze)({})"),
        ("String.fromCharCode", "(k ^ 0 || String.fromCharCode)(65)"),
    ] {
        for patch in ["delete @;", "@ = 5;", "[@] = [5];", "@++;"] {
            let source = local(&format!("{} {}", patch.replace('@', member), printed(read)));
            let code = default_lane(&source);
            assert!(code.contains("k ^ 0"), "{source}\n{code}");
            rows.push((format!("{member}.js"), source));
        }
    }
    node_equal(&rows);
}

const CHAINED: [(&str, &str); 16] = [
    ("delete Object?.freeze;", "(k ^ 0 || Object.freeze)({})"),
    (
        "delete Object?.[\"freeze\"];",
        "(k ^ 0 || Object.freeze)({})",
    ),
    ("delete Object?.[`freeze`];", "(k ^ 0 || Object.freeze)({})"),
    (
        "const n = \"freeze\"; delete Object?.[n];",
        "(k ^ 0 || Object.freeze)({})",
    ),
    ("delete (Object?.freeze);", "(k ^ 0 || Object.freeze)({})"),
    (
        "delete globalThis?.Object.freeze;",
        "(k ^ 0 || Object.freeze)({})",
    ),
    (
        "delete globalThis.Object?.freeze;",
        "(k ^ 0 || Object.freeze)({})",
    ),
    (
        "delete (globalThis?.Object).freeze;",
        "(k ^ 0 || Object.freeze)({})",
    ),
    (
        "delete (globalThis?.Object)?.freeze;",
        "(k ^ 0 || Object.freeze)({})",
    ),
    (
        "(globalThis?.Object).freeze = 5;",
        "(k ^ 0 || Object.freeze)({})",
    ),
    (
        "[(globalThis?.Object).freeze] = [5];",
        "(k ^ 0 || Object.freeze)({})",
    ),
    ("delete globalThis?.isNaN;", "(k ^ 0 || isNaN)(1)"),
    ("delete globalThis?.[\"isNaN\"];", "(k ^ 0 || isNaN)(1)"),
    (
        "delete String?.fromCharCode;",
        "(k ^ 0 || String.fromCharCode)(65)",
    ),
    ("delete Reflect?.has;", "(k ^ 0 || Reflect.has)({}, \"a\")"),
    (
        "(globalThis?.String).fromCharCode = 5;",
        "(k ^ 0 || String.fromCharCode)(65)",
    ),
];

#[test]
fn a_patch_through_an_optional_chain_keeps_the_printed_read() {
    let mut rows = Vec::new();
    for (patch, read) in CHAINED {
        let source = local(&format!("{patch} {}", printed(read)));
        let code = default_lane(&source);
        assert!(code.contains("k ^ 0"), "{source}\n{code}");
        rows.push(("chained.js".to_string(), source));
    }
    node_equal(&rows);
}
