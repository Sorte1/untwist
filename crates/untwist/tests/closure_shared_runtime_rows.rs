use std::path::Path;

use untwist::{Options, Pipeline};
use untwist_testing::node_rows::node_or_skip;

type Row = (String, Vec<String>);

const HARNESS: &str = r#"
const vm = require("vm");
const rows = JSON.parse(require("fs").readFileSync(__dirname + "/rows.json", "utf8"));
const show = (value) => { try { return String(value); } catch (e) { return typeof value; } };
console.log(JSON.stringify(rows.map((texts) => {
  const lines = [];
  const log = (...values) => lines.push(values.map(show).join(" "));
  const context = vm.createContext({ console: { log } });
  for (const text of texts) {
    try { vm.runInContext(text, context); } catch (e) { lines.push("THROW " + (e && e.name)); }
  }
  return lines.join("\n");
})));
"#;

const RUNTIMES: [(&str, &str, &str); 2] = [
    ("inc-simple.js", "$jscomp", "$jscomp.global"),
    ("inc-advanced.js", "GLOBAL", "GLOBAL"),
];

const MEMBER_CHANGES: [&str; 38] = [
    "Object.defineProperty($jscomp, \"global\", { value: {} });",
    "$jscomp.global = {};",
    "var j = $jscomp; j.global = {};",
    "Object.assign($jscomp, { global: {} });",
    "Reflect.set($jscomp, \"global\", {});",
    "delete $jscomp.global;",
    "function rep(o) { o.global = {}; } rep($jscomp);",
    "[$jscomp][0].global = {};",
    "globalThis.$jscomp.global = {};",
    "globalThis[\"$js\" + \"comp\"].global = {};",
    "for (var k of Object.getOwnPropertyNames(globalThis)) if (k.length === 7 && k[0] === \"$\") globalThis[k].global = {};",
    "(0, eval)(\"$jscomp\").global = {};",
    "Reflect.get(globalThis, \"$js\" + \"comp\").global = {};",
    "Object.values(globalThis).forEach(function (v) { if (v && v.polyfill) v.global = {}; });",
    "for (var k in globalThis) if (globalThis[k] && globalThis[k].polyfill) globalThis[k].global = {};",
    "const { [\"$js\" + \"comp\"]: found } = globalThis; found.global = {};",
    "const { ...every } = globalThis; every[\"$js\" + \"comp\"].global = {};",
    "var found; ({ [\"$js\" + \"comp\"]: found } = globalThis); found.global = {};",
    "const w = globalThis; w[\"$js\" + \"comp\"].global = {};",
    "this[\"$js\" + \"comp\"].global = {};",
    "globalThis.globalThis[\"$js\" + \"comp\"].global = {};",
    "(0, globalThis)[\"$js\" + \"comp\"].global = {};",
    "globalThis?.[\"$js\" + \"comp\"].valueOf().valueOf(globalThis[\"$js\" + \"comp\"].global = {});",
    "with (globalThis) { this[\"$js\" + \"comp\"].global = {}; }",
    "(function () { return this[\"$js\" + \"comp\"]; })().global = {};",
    "(function () { return this; })()[\"$js\" + \"comp\"].global = {};",
    "(() => globalThis)()[\"$js\" + \"comp\"].global = {};",
    "[globalThis][0][\"$js\" + \"comp\"].global = {};",
    "({ g: globalThis }).g[\"$js\" + \"comp\"].global = {};",
    "(0, eval)(\"$js\" + \"comp\").global = {};",
    "Function(\"return $js\" + \"comp\")().global = {};",
    "new Function(\"return this\")()[\"$js\" + \"comp\"].global = {};",
    "Object.getOwnPropertyDescriptor(globalThis, \"$js\" + \"comp\").value.global = {};",
    "Object.entries(Object.getOwnPropertyDescriptors(globalThis)).forEach(function (e) { if (e[1].value && e[1].value.polyfill) e[1].value.global = {}; });",
    "async function f() { return globalThis; } var it = { get x() { return globalThis; } }; it.x[\"$js\" + \"comp\"].global = {};",
    "class A { static g = globalThis; } A.g[\"$js\" + \"comp\"].global = {};",
    "let g; g = globalThis; g[\"$js\" + \"comp\"].global = {};",
    "(globalThis || {})[\"$js\" + \"comp\"].global = {};",
];

const SEEDS: [&str; 17] = [
    "const w = globalThis; w.NAME = VALUE;",
    "const w = globalThis; w[\"NAME\"] = VALUE;",
    "const w = globalThis, n = \"NAME\"; w[n] = VALUE;",
    "const w = globalThis; w[\"HEAD\" + \"TAIL\"] = VALUE;",
    "const w = globalThis; w[[\"HEAD\", \"TAIL\"].join(\"\")] = VALUE;",
    "const w = globalThis; w[`HEAD${\"TAIL\"}`] = VALUE;",
    "const w = globalThis, v = w; v.NAME = VALUE;",
    "const w = globalThis; [w.NAME] = [VALUE];",
    "Reflect.set(globalThis, \"NAME\", VALUE);",
    "Reflect.set(globalThis, \"HEAD\" + \"TAIL\", VALUE);",
    "Reflect.defineProperty(globalThis, \"HEAD\" + \"TAIL\", { value: VALUE, writable: true, configurable: true });",
    "Object.assign(globalThis, { [\"HEAD\" + \"TAIL\"]: VALUE });",
    "(function (g) { g[\"HEAD\" + \"TAIL\"] = VALUE; })(globalThis);",
    "(function () { this[\"HEAD\" + \"TAIL\"] = VALUE; })();",
    "(0, eval)(\"HEAD\" + \"TAIL = VALUE\");",
    "Function(\"HEAD\" + \"TAIL = VALUE\")();",
    "globalThis.__defineGetter__(\"HEAD\" + \"TAIL\", function () { return VALUE; });",
];

const REPLACED_IN_THE_FILE: [&str; 19] = [
    "var g = globalThis; g.NAME = VALUE;",
    "let g = globalThis; g.NAME = VALUE;",
    "(function (g) { g.NAME = VALUE; })(globalThis);",
    "Object.assign(globalThis, { NAME: VALUE });",
    "Reflect.set(globalThis, \"NAME\", VALUE);",
    "Object.defineProperty(globalThis, \"NAME\", { value: VALUE });",
    "(0, eval)(\"NAME = VALUE\");",
    "Function(\"NAME = VALUE\")();",
    "const k = \"NAME\"; globalThis[k] = VALUE;",
    "globalThis[`NAME`] = VALUE;",
    "const g = globalThis, h = g; h.NAME = VALUE;",
    "const g = this; g.NAME = VALUE;",
    "globalThis[\"HEAD\" + \"TAIL\"] = VALUE;",
    "this.globalThis = { zz: 1 };",
    "function f() { globalThis = { zz: 1 }; } f();",
    "(0, eval)(\"globalThis = { zz: 1 }\");",
    "var g = globalThis; g.globalThis = { zz: 1 };",
    "Object.defineProperty(this, \"globalThis\", { value: { zz: 1 } });",
    "[globalThis] = [{ zz: 1 }];",
];

const FACTORIES: [&str; 8] = [
    "function (a, b = console.log(\"ran\")) { if (a) return a; }",
    "function (a, { length } = console.log(\"ran\")) { if (a) return a; }",
    "function (a, [b] = (console.log(\"ran\"), [])) { if (a) return a; }",
    "function (a, ...[b = console.log(\"ran\")]) { if (a) return a; }",
    "function (a = console.log(\"ran\")) { if (a) return a; }",
    "function (a) { if (a) return a; function a() { return 7; } }",
    "function (a, a) { if (a) return a; return function () { return 7; }; }",
    "function (a) { return a ? a : 1; function a() { return 7; } }",
];

fn data(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data/closure_r23b")
        .join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|err| panic!("{}: {err}", path.display()))
}

fn renamed_global(text: &str) -> String {
    let (before, _) = text
        .split_once("=ea(this)")
        .or_else(|| {
            text.split_once("(this)")
                .map(|(head, tail)| (head.rsplit_once('=').map_or(head, |(name, _)| name), tail))
        })
        .expect("the ADVANCED runtime computes the global object");
    before
        .rsplit(|c: char| !(c.is_alphanumeric() || c == '_' || c == '$'))
        .next()
        .expect("a name")
        .to_string()
}

fn outputs(unsafe_transforms: bool, inputs: &[String]) -> Vec<String> {
    let options = Options {
        unsafe_transforms,
        unpack: false,
        jsx: false,
        ..Options::default()
    };
    let sources: Vec<&str> = inputs.iter().map(String::as_str).collect();
    Pipeline::new(options).run_many(&sources).codes
}

fn printed(node: &Path, rows: &[Vec<String>]) -> Vec<String> {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("rows.json"),
        serde_json::to_string(rows).unwrap(),
    )
    .unwrap();
    let main = dir.path().join("run.cjs");
    std::fs::write(&main, HARNESS).unwrap();
    let seen = untwist_testing::node::run(node, &main)
        .unwrap()
        .expect("the rows finish");
    serde_json::from_str(&seen.stdout).unwrap()
}

fn assert_same(rows: &[Row], unsafe_transforms: bool) {
    let Some(node) = node_or_skip() else {
        return;
    };
    let before: Vec<Vec<String>> = rows.iter().map(|(_, inputs)| inputs.clone()).collect();
    let after: Vec<Vec<String>> = before
        .iter()
        .map(|inputs| outputs(unsafe_transforms, inputs))
        .collect();
    let wrong: Vec<String> = printed(&node, &before)
        .into_iter()
        .zip(printed(&node, &after))
        .zip(rows)
        .filter(|((want, got), _)| want != got)
        .map(|((want, got), (label, _))| format!("{label}: want {want:?} got {got:?}"))
        .collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

fn filled(form: &str, name: &str, value: &str) -> String {
    let middle = name.len().div_ceil(2).min(name.len() - 1);
    form.replace("NAME", name)
        .replace("HEAD", &name[..middle])
        .replace("TAIL", &name[middle..])
        .replace("VALUE", value)
}

fn member_rows() -> Vec<Row> {
    let later = "function later() { console.log(typeof $jscomp.global.Math); }";
    let text = format!("{}\n{later}", data("inc-simple.js"));
    MEMBER_CHANGES
        .iter()
        .flat_map(|change| {
            let other = format!("{change}\nlater();");
            [
                (format!("after {change}"), vec![text.clone(), other.clone()]),
                (
                    format!("last of three {change}"),
                    vec![text.clone(), "var between = 1;".to_string(), other],
                ),
            ]
        })
        .collect()
}

fn seeded_rows() -> Vec<Row> {
    let mine = "function (a) { console.log(\"mine\", a); }";
    let fixed = format!("Object.defineProperty({{}}, \"polyfill\", {{ value: {mine} }})");
    let simple = data("inc-simple.js");
    SEEDS
        .iter()
        .flat_map(|seed| {
            let other = filled(seed, "$jscomp", &fixed.replace('"', "'"));
            [
                (
                    format!("before {seed}"),
                    vec![other.clone(), simple.clone()],
                ),
                (
                    format!("after {seed}"),
                    vec![
                        format!(
                            "{simple}\nfunction later() {{ console.log(typeof $jscomp.global); }}"
                        ),
                        format!("{other}\nlater();"),
                    ],
                ),
            ]
        })
        .collect()
}

fn global_rows() -> Vec<Row> {
    let mut rows = Vec::new();
    for (file, name, path) in RUNTIMES {
        let text = data(file);
        let renamed = renamed_global(&text);
        let name = name.replace("GLOBAL", &renamed);
        let path = path.replace("GLOBAL", &renamed);
        let value = match name.as_str() {
            "$jscomp" => "{ global: { zz: 1 } }",
            _ => "{ zz: 1 }",
        };
        for form in REPLACED_IN_THE_FILE {
            let change = filled(&format!("{form} "), &format!("{name}~"), value).replace('~', "");
            let read = format!("console.log({path}.zz, typeof {path}.Math);");
            rows.push((
                format!("{file} {form}"),
                vec![format!("{text}\n{change}\n{read}")],
            ));
            rows.push((
                format!("{file} from another script {form}"),
                vec![
                    format!("{text}\nfunction later() {{ {read} }}"),
                    format!("{change}\nlater();"),
                ],
            ));
        }
    }
    rows
}

fn factory_rows() -> Vec<Row> {
    let text = data("inc-simple.js");
    FACTORIES
        .iter()
        .map(|factory| {
            let call = format!("$jscomp.polyfill(\"Map\", {factory}, \"es6\", \"es3\");");
            let read = "console.log(typeof Map, Map.name, Map.length);";
            (factory.to_string(), vec![format!("{text}\n{call}\n{read}")])
        })
        .collect()
}

#[test]
fn a_runtime_member_that_another_script_changes_is_read_in_the_default_lane() {
    assert_same(&member_rows(), false);
}

#[test]
fn a_runtime_that_another_script_names_is_kept_under_unsafe() {
    let named: Vec<Row> = member_rows()
        .into_iter()
        .filter(|(label, _)| label.contains("$jscomp"))
        .collect();
    assert_same(&named, true);
}

#[test]
fn a_runtime_that_another_script_seeds_is_kept_in_the_default_lane() {
    assert_same(&seeded_rows(), false);
}

#[test]
fn the_global_object_is_named_only_while_the_runtime_still_holds_it() {
    assert_same(&global_rows(), false);
}

#[test]
fn a_factory_that_does_more_than_return_the_native_value_is_kept() {
    assert_same(&factory_rows(), false);
    assert_same(&factory_rows(), true);
}

#[test]
fn a_factory_with_plain_extra_parameters_still_goes() {
    let call = "$jscomp.polyfill(\"Map\", function (a, b) { if (a) return a; }, \"es6\", \"es3\");";
    let code = outputs(false, &[format!("{}\n{call}", data("inc-simple.js"))]).join("\n");
    assert!(!code.contains("polyfill(\"Map\""), "{code}");
}

#[test]
fn the_global_object_is_still_named_in_a_file_that_leaves_the_runtime_alone() {
    let read = "console.log(typeof $jscomp.global.Math);";
    let text = format!("{}\n{read}", data("inc-simple.js"));
    let code = outputs(false, &[text]).join("\n");
    assert!(code.contains("typeof globalThis.Math"), "{code}");
}

#[test]
fn early_polyfills_still_go_beside_a_harmless_script() {
    let codes = outputs(false, &["var mine = 1;".to_string(), data("map-simple.js")]);
    assert!(!codes[1].contains("polyfill(\"Map\""), "{}", codes[1]);
}
