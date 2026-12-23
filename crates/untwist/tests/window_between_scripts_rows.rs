use untwist::{Options, Pipeline};
use untwist_testing::node::run;
use untwist_testing::node_rows::{node_or_skip, observed};

const HOST: &str = r#"
for (const name of ["window", "self", "frames", "top", "parent"]) {
  Object.defineProperty(globalThis, name, { value: globalThis, writable: true, configurable: true });
}
globalThis.document = { get defaultView() { return globalThis; } };
globalThis.ownerDocument = document;
let handlers = [];
globalThis.listen = (handler) => { handlers.push(handler); };
globalThis.dispatch = () => { handlers.forEach((handler) => handler({ view: globalThis, target: globalThis })); };
"#;

const OUT: &str = r#"console.log(JSON.parse('{"a":1}').a);"#;
const FAKE: &str = "{ parse: () => ({ a: 9 }) }";

const HOLDS: [&str; 4] = [
    "var last; listen((e) => { last = e.view; });",
    "let last; listen((e) => { last = e.view; });",
    "var last; listen((e) => { last = e.target; });",
    "var last = document.defaultView;",
];

const OWN_WRITES: [&str; 12] = [
    "last[k] = v;",
    "last.ownerDocument.defaultView[k] = v;",
    "const x = last; x[k] = v;",
    "last.JSON = v;",
    "Object.defineProperty(last, k, { value: v, configurable: true });",
    "Object.assign(last, { [k]: v });",
    "last.window.window[k] = v;",
    "((o) => { o[k] = v; })(last);",
    "[last].forEach((o) => { o[k] = v; });",
    "const box = { last }; box.last[k] = v;",
    "(() => last)()[k] = v;",
    "globalThis.last[k] = v;",
];

const OTHER_WRITES: [&str; 9] = [
    "last[k] = v;",
    "last.JSON = v;",
    "last.ownerDocument.defaultView[k] = v;",
    "globalThis.last[k] = v;",
    "document.defaultView.last[k] = v;",
    "document.defaultView[\"la\" + \"st\"][k] = v;",
    "document.defaultView[[\"la\", \"st\"].join(\"\")][k] = v;",
    "for (const n in document.defaultView) if (n.length === 4 && n[0] === \"l\") document.defaultView[n][k] = v;",
    "const { [[\"la\", \"st\"].join(\"\")]: x } = document.defaultView; x[k] = v;",
];

const SWAPS: [&str; 18] = [
    "store = document.defaultView;",
    "var store = document.defaultView;",
    "document.defaultView.store = document.defaultView;",
    "document.defaultView[\"store\"] = document.defaultView;",
    "document.defaultView[\"st\" + \"ore\"] = document.defaultView;",
    "document.defaultView[[\"st\", \"ore\"].join(\"\")] = document.defaultView;",
    "const w = document.defaultView; w.store = w;",
    "((o) => { o.store = o; })(document.defaultView);",
    "((o, n) => { o[n] = o; })(document.defaultView, [\"st\", \"ore\"].join(\"\"));",
    "({ defaultView: store } = document);",
    "[store] = [document.defaultView];",
    "for (store of [document.defaultView]);",
    "for (var store of [document.defaultView]);",
    "this.store = document.defaultView;",
    "globalThis[\"st\" + \"ore\"] = document.defaultView;",
    "Object.assign(globalThis, { store: document.defaultView });",
    "Object.defineProperty(globalThis, \"store\", { value: document.defaultView, configurable: true, writable: true });",
    "Reflect.set(document.defaultView, \"store\", document.defaultView);",
];

const STORES: [&str; 3] = [
    "var store = {}; var put = (k, v) => { store[k] = v; };",
    "var store = []; function put(k, v) { store[k] = v; }",
    "function store() {} function put(k, v) { Object.assign(store, { [k]: v }); }",
];

const HELD_STORES: [&str; 8] = [
    "const put = (k, v) => { const go = (store) => { store[k] = v; }; go(document.defaultView); };",
    "const put = (k, v) => { const go = (store) => { var store; store[k] = v; }; go(document.defaultView); };",
    "const put = (k, v) => { const go = (store = {}) => { store[k] = v; }; go(document.defaultView); };",
    "const put = (k, v) => { let store = {}; [store] = [document.defaultView]; store[k] = v; };",
    "const put = (k, v) => { for (var store of [document.defaultView]) store[k] = v; };",
    "const put = (k, v) => { var store = {}; var store = [document.defaultView][0]; store[k] = v; };",
    "const put = (k, v) => { try { throw document.defaultView; } catch (store) { store[k] = v; } };",
    "const put = (k, v) => { let store = {}; store = [document.defaultView].pop(); store[k] = v; };",
];

fn call() -> String {
    format!("put(\"JSON\", {FAKE});")
}

fn layouts(owner: String, change: String) -> Vec<Vec<String>> {
    vec![
        vec![owner.clone(), format!("{change}\n{OUT}")],
        vec![owner.clone(), change.clone(), OUT.to_string()],
        vec![
            format!("const out = () => {OUT}"),
            owner,
            format!("{change}\nout();"),
        ],
    ]
}

fn own_write_rows() -> Vec<Vec<String>> {
    HOLDS
        .iter()
        .flat_map(|hold| OWN_WRITES.iter().map(move |write| (hold, write)))
        .flat_map(|(hold, write)| {
            let owner = format!("{hold} function put(k, v) {{ {write} }} dispatch();");
            layouts(owner, call())
        })
        .collect()
}

fn other_write_rows() -> Vec<Vec<String>> {
    HOLDS
        .iter()
        .flat_map(|hold| OTHER_WRITES.iter().map(move |write| (hold, write)))
        .filter(|(hold, write)| hold.starts_with("var") || !write.contains("defaultView[\"la\""))
        .flat_map(|(hold, write)| {
            let change = format!("function put(k, v) {{ {write} }} {}", call());
            layouts(format!("{hold} dispatch();"), change)
        })
        .collect()
}

fn swap_rows() -> Vec<Vec<String>> {
    STORES
        .iter()
        .flat_map(|store| SWAPS.iter().map(move |swap| (store, swap)))
        .flat_map(|(store, swap)| {
            let apart = layouts(store.to_string(), format!("{swap}\n{}", call()));
            let own = layouts(format!("{store}\n{swap}"), call());
            [apart, own].concat()
        })
        .collect()
}

fn held_rows() -> Vec<Vec<String>> {
    HELD_STORES
        .iter()
        .flat_map(|store| layouts(store.to_string(), call()))
        .collect()
}

fn reader_rows() -> Vec<Vec<String>> {
    let readers = format!("function out() {{ {OUT} }} function name() {{ return \"mine\"; }}");
    let show = "console.log(name()); out();";
    let puts = [
        "function put(o, k, v) { o[k] = v; }",
        "const put = (o, k, v) => { Object.assign(o, { [k]: v }); };",
    ];
    let holds = [
        "let last = document.defaultView;",
        "const last = document.defaultView;",
        "var last = document.defaultView;",
        "({ defaultView: last } = document);",
        "const { defaultView: last } = document;",
        "let last; listen((e) => { last = e.target; }); dispatch();",
    ];
    let change = format!("put(last, \"JSON\", {FAKE}); put(last, \"name\", () => \"theirs\");");
    puts.iter()
        .flat_map(|put| holds.iter().map(move |hold| (put, hold)))
        .flat_map(|(put, hold)| {
            [
                vec![
                    format!("{readers} {hold} {put}"),
                    format!("{change} {show}"),
                ],
                vec![
                    format!("{hold} {put}"),
                    readers.clone(),
                    change.clone(),
                    show.to_string(),
                ],
                vec![
                    format!("{readers} {put}"),
                    hold.to_string(),
                    format!("{change} {show}"),
                ],
                vec![
                    format!("{readers} {hold}"),
                    format!("{put} {change} {show}"),
                ],
                vec![put.to_string(), format!("{readers} {hold} {change} {show}")],
            ]
        })
        .collect()
}

fn outputs(scripts: &[String]) -> Vec<String> {
    let sources: Vec<&str> = scripts.iter().map(String::as_str).collect();
    Pipeline::new(Options {
        unpack: false,
        ..Options::default()
    })
    .run_many(&sources)
    .codes
}

fn page(rows: &[Vec<String>]) -> String {
    let rows = serde_json::to_string(rows).unwrap();
    let host = serde_json::to_string(HOST).unwrap();
    format!(
        "const vm = require(\"vm\");\nfor (const scripts of {rows}) {{\n  const lines = [];\n  const context = vm.createContext({{ atob, console: {{ log: (...a) => lines.push(a.join(\" \")) }} }});\n  vm.runInContext({host}, context);\n  for (const script of scripts) {{\n    try {{ vm.runInContext(script, context); }} catch (e) {{ lines.push(\"THROW \" + (e && e.name)); }}\n  }}\n  console.log(JSON.stringify(lines));\n}}\n"
    )
}

fn printed(node: &std::path::Path, rows: &[Vec<String>]) -> Vec<String> {
    let temp = tempfile::tempdir().unwrap();
    let main = temp.path().join("page.cjs");
    std::fs::write(&main, page(rows)).unwrap();
    let out = run(node, &main).unwrap().expect("the page ends");
    observed(&out).lines().map(str::to_string).collect()
}

fn assert_none_throws(rows: &[Vec<String>]) {
    let Some(node) = node_or_skip() else {
        return;
    };
    let lines = printed(&node, rows);
    let thrown = lines.iter().filter(|line| line.contains("THROW")).count();
    assert_eq!(thrown, 0, "{lines:?}");
}

fn assert_same(rows: &[Vec<String>]) {
    let Some(node) = node_or_skip() else {
        return;
    };
    let folded: Vec<Vec<String>> = rows.iter().map(|row| outputs(row)).collect();
    let before = printed(&node, rows);
    let after = printed(&node, &folded);
    assert!(before.len() >= rows.len(), "{before:?}");
    let wrong: Vec<String> = rows
        .iter()
        .zip(before.iter().zip(&after))
        .filter(|(_, (before, after))| before != after)
        .map(|(row, (before, after))| format!("{before} became {after}: {row:#?}"))
        .collect();
    assert!(
        wrong.is_empty(),
        "{} of {} wrong\n{}",
        wrong.len(),
        rows.len(),
        wrong.join("\n")
    );
}

#[test]
fn a_write_through_the_scripts_own_kept_window_is_seen_by_the_others() {
    assert_same(&own_write_rows());
}

#[test]
fn a_write_through_a_window_another_script_kept_is_seen() {
    assert_same(&other_write_rows());
}

#[test]
fn a_store_that_is_swapped_for_the_window_is_not_harmless() {
    assert_same(&swap_rows());
}

#[test]
fn a_local_that_may_get_the_window_is_not_a_harmless_store() {
    assert_same(&held_rows());
}

#[test]
fn a_script_sees_a_write_another_makes_with_its_window_and_its_writer() {
    assert_same(&reader_rows());
}

const FOLDED: &str = "console.log(1)";

fn folds(scripts: &[&str]) -> bool {
    let scripts: Vec<String> = scripts.iter().map(|text| text.to_string()).collect();
    outputs(&scripts).iter().any(|code| code.contains(FOLDED))
}

const NAMED_WRITES: [&str; 7] = [
    "last.JSON = FAKE;",
    "last[\"JS\" + \"ON\"] = FAKE;",
    "Object.defineProperty(last, \"JSON\", { value: FAKE, configurable: true });",
    "Reflect.set(last, \"JSON\", FAKE);",
    "delete last.JSON; last.JSON = FAKE;",
    "(() => last)().JSON = FAKE;",
    "(last || last).JSON = FAKE;",
];

const NAMES: [(&str, &str, &str); 7] = [
    ("JSON", FAKE, "JSON.parse('{\"a\":1}').a"),
    ("Math", "{ pow: () => 77 }", "Math.pow(2, 3)"),
    (
        "String",
        "{ fromCharCode: () => \"Z\" }",
        "String.fromCharCode(65)",
    ),
    ("Object", "{ keys: () => [7] }", "Object.keys({ a: 1 })[0]"),
    ("Number", "() => 55", "Number(\"7\")"),
    ("atob", "() => \"FAKE\"", "atob(\"YQ==\")"),
    ("parseInt", "() => 55", "parseInt(\"7\")"),
];

fn named_rows() -> Vec<Vec<String>> {
    let shows: Vec<&str> = NAMES.iter().map(|(_, _, show)| *show).collect();
    let show = format!("console.log(\"a\".concat(\"b\"), {});", shows.join(", "));
    let writes = NAMES
        .iter()
        .map(|(name, value, _)| format!("last.{name} = {value};"))
        .chain(NAMED_WRITES.iter().map(|write| write.replace("FAKE", FAKE)));
    writes
        .flat_map(|write| {
            let hold = "const last = document.defaultView;";
            let more = "((o, k, v) => { o[k] = v; })(last, \"Math\", { pow: () => 77 });";
            [
                vec![hold.to_string(), format!("{write} {show}")],
                vec![hold.to_string(), write.clone(), show.clone()],
                vec![
                    hold.to_string(),
                    format!("const out = () => {show}"),
                    format!("{write} out();"),
                ],
                vec![hold.to_string(), format!("{write} {more} {show}")],
                vec![
                    hold.to_string(),
                    format!("{write} {show}"),
                    format!("{more} {show}"),
                ],
                vec![format!("{hold} {show}"), format!("{write} {show}")],
            ]
        })
        .collect()
}

#[test]
fn every_built_in_written_by_name_through_a_kept_window_is_seen() {
    assert_none_throws(&named_rows());
    assert_same(&named_rows());
}

#[test]
fn a_write_by_name_through_a_kept_window_blocks_only_that_name() {
    for write in NAMED_WRITES {
        let writer = format!(
            "{} console.log(\"a\".concat(\"b\")); {OUT}",
            write.replace("FAKE", FAKE)
        );
        let codes = outputs(&["const last = document.defaultView;".to_string(), writer]);
        assert!(!codes[1].contains("concat"), "{}", codes[1]);
        assert!(codes[1].contains("JSON.parse("), "{}", codes[1]);
    }
}

#[test]
fn a_write_under_an_unknown_key_beside_a_named_one_still_blocks_every_name() {
    let writer = format!(
        "last.JSON = {FAKE}; ((o, k, v) => {{ o[k] = v; }})(last, name, 1); console.log(\"a\".concat(\"b\"));"
    );
    let codes = outputs(&["const last = document.defaultView;".to_string(), writer]);
    assert!(codes[1].contains("concat"), "{}", codes[1]);
}

const KEPT: &str = "var last; listen((e) => { last = e.target; });";
const OWN_STORE: &str = "var store = {}; function save(k, v) { store[k] = v; } save(name, 1);";

#[test]
fn a_store_and_a_kept_target_no_other_script_names_stay_harmless() {
    for scripts in [
        vec![OWN_STORE, OUT],
        vec![KEPT, OUT],
        vec![KEPT, OWN_STORE, OUT],
        vec![OWN_STORE, "((o) => o.focus())(event.target);", OUT],
        vec![KEPT, "((o, k, v) => { o[k] = v; })(box, name, 1);", OUT],
        vec![
            "(() => { const store = []; store[name] = 1; })();",
            "((o) => o.focus())(event.target);",
            OUT,
        ],
    ] {
        assert!(folds(&scripts), "{scripts:?}");
    }
}

#[test]
fn a_target_that_is_handed_on_beside_an_unknown_write_keeps_the_call() {
    let passed = "((o) => o.focus())(event.target);";
    let writer = "((o, k, v) => { o[k] = v; })(box, name, 1);";
    assert!(!folds(&[passed, writer, OUT]));
}
