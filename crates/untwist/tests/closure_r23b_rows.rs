use std::path::Path;

use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{self, node_or_skip, Mode};

type Rows = Vec<(String, String)>;

const FRONT: [&str; 21] = [
    "var N=!1;",
    "var N=null;",
    "var N=\"\";",
    "var other=1,N=0;",
    "var N=void 0;",
    "var N=function(){};",
    "function N(){}",
    "{function N(){}}",
    "var N;",
    "let N;",
    "let N=0;",
    "class N{}",
    "const N=1;",
    "var {N}={N:1};",
    "var [N]=[1];",
    "if(0){var N=1}",
    "for(var N=0;N<1;N++);",
    "{function N(){}}var other=N;",
    "var N=N;",
    "var N=N||{};",
    "function N(){}var N;",
];

const POLYFILL: &str =
    "POLYFILL(\"Array.prototype.at\",function(a){return a?a:helper},\"es_2022\",\"es3\");";

const SETTER: &str = "Object.defineProperty(Object.prototype,Symbol.iterator,{set:function(){console.log(\"set\")},configurable:true});";

const MEMBER: &str = "var o={};o[Symbol.iterator]=function(){return 1};console.log(Object.getOwnPropertySymbols(o).length);";

const LATE: &str = "POLYFILL(\"Map\",function(a){return a},\"es6\",\"es3\");";

const REPLACED: &str = "function(a){console.log(\"polyfill\",a)}";

fn data(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data/closure_r23b")
        .join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|err| panic!("{}: {err}", path.display()))
}

fn transformed(unsafe_transforms: bool, commonjs_goal: bool, text: &str) -> String {
    let options = Options {
        unsafe_transforms,
        commonjs_goal,
        unpack: false,
        jsx: false,
        ..Options::default()
    };
    Pipeline::new(options).run(text).code().to_string()
}

fn module_code(text: &str) -> String {
    transformed(false, false, &format!("export {{}};\n{text}"))
}

fn assert_default_lane(rows: &Rows) {
    let Some(node) = node_or_skip() else {
        return;
    };
    let run = |text: &str| transformed(false, false, text);
    let modes: [Mode<'_>; 1] = [("default", &run)];
    let wrong = node_rows::mismatches(&node, rows, &modes);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

fn assert_commonjs(rows: &Rows) {
    let Some(node) = node_or_skip() else {
        return;
    };
    let run = |text: &str| transformed(false, true, text);
    let modes: [Mode<'_>; 1] = [("default", &run)];
    let wrong = node_rows::commonjs_mismatches(&node, rows, &modes);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

fn assert_unsafe(rows: &Rows) {
    let Some(node) = node_or_skip() else {
        return;
    };
    let run = |text: &str| transformed(true, false, text);
    let modes: [Mode<'_>; 1] = [("unsafe", &run)];
    let wrong = node_rows::mismatches(&node, rows, &modes);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

fn printed_as_module(node: &Path, text: &str) -> (String, bool) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("program.mjs");
    std::fs::write(&path, text).unwrap();
    let seen = untwist_testing::node::run(node, &path)
        .unwrap()
        .expect("the module finishes");
    (seen.stdout, seen.exit == Some(0))
}

fn shadowing_rows() -> Rows {
    let mut rows = Vec::new();
    for (program, name) in [
        ("map-simple.js", "Map"),
        ("map-simple.js", "Symbol"),
        ("map-advanced.js", "Map"),
        ("gen-simple.js", "Set"),
        ("gen-advanced.js", "Set"),
    ] {
        let text = data(program);
        for form in FRONT {
            let line = form.replace('N', name);
            rows.push((format!("{program} front {line}"), format!("{line}\n{text}")));
            rows.push((format!("{program} back {line}"), format!("{text}\n{line}")));
        }
    }
    let registration = "$jscomp.polyfill(\"Map\"";
    rows.push((
        "between runtime definitions".to_string(),
        data("map-simple.js").replacen(registration, &format!("var Map=!1;{registration}"), 1),
    ));
    rows
}

#[test]
fn a_declared_built_in_name_keeps_its_polyfill_in_a_script() {
    assert_default_lane(&shadowing_rows());
}

#[test]
fn a_declared_built_in_name_is_local_in_commonjs() {
    assert_commonjs(&shadowing_rows());
}

#[test]
fn a_declared_built_in_name_is_local_in_a_module() {
    let Some(node) = node_or_skip() else {
        return;
    };
    for (label, text) in shadowing_rows() {
        if label.ends_with("function Map(){}var Map;")
            || label.ends_with("function Symbol(){}var Symbol;")
            || label.ends_with("function Set(){}var Set;")
        {
            continue;
        }
        let before = printed_as_module(&node, &format!("export {{}};\n{text}"));
        let after = printed_as_module(&node, &module_code(&text));
        assert_eq!(after, before, "{label}");
    }
}

#[test]
fn an_unrelated_literal_var_still_lets_the_polyfills_go() {
    let text = format!("var mine=0;\n{}", data("map-simple.js"));
    let code = transformed(false, false, &text);
    assert!(!code.contains("polyfill(\"Map\""), "{code}");
}

fn helper_rows() -> Rows {
    let uses = [
        (
            "function helper(){return 42}",
            "console.log(typeof helper);",
        ),
        ("var helper=0;", "helper++;console.log(helper);"),
        ("var helper=0;", "helper=5;console.log(helper);"),
        ("var helper=0;", "[helper]=[7];console.log(1);"),
        ("var helper=0;", "for(helper of [1,2]);console.log(1);"),
        ("var helper=0;", "({a:helper}={a:3});console.log(1);"),
        ("var helper=0;", "console.log({helper});"),
        (
            "var helper=function(){return second()};function second(){return 6}",
            "console.log(helper());",
        ),
        (
            "function helper(){return second}var second=1;",
            "second+=1;console.log(second);",
        ),
        (
            "function helper(){return PATH}",
            "console.log(typeof helper());",
        ),
        (
            "function helper(){return 42}",
            "function user(){return helper}console.log(user()());",
        ),
        (
            "function helper(){return 42}",
            "var $jscomp$q=function(){return helper()};console.log(1);",
        ),
        ("function helper(){return 42}", "console.log(1);"),
    ];
    let mut rows = Vec::new();
    for (program, polyfill, path) in [
        ("inc-simple.js", "$jscomp.polyfill", "$jscomp.global"),
        ("inc-advanced.js", "l", "k"),
    ] {
        let text = data(program);
        for (declared, used) in uses {
            let line = format!("{declared}\n{POLYFILL}\n{used}")
                .replace("POLYFILL", polyfill)
                .replace("PATH", path);
            rows.push((format!("{program} {used}"), format!("{text}\n{line}\n")));
        }
    }
    rows
}

#[test]
fn a_helper_of_a_removed_polyfill_stays_while_kept_code_uses_it() {
    assert_unsafe(&helper_rows());
    assert_commonjs(&helper_rows());
}

#[test]
fn an_unused_helper_of_a_removed_polyfill_still_goes() {
    let rows = helper_rows();
    let (_, text) = &rows[12];
    let code = transformed(true, false, text);
    assert!(!code.contains("helper"), "{code}");
}

fn kept_registration_rows() -> Rows {
    let evil = format!("if(a)return a;{SETTER}return function(){{return 9}}");
    let called = "if(a)return a;evil();return function(){}".to_string();
    let first = "POLYFILL(\"Array.prototype.includes\",function(a){return a?a:1},\"es7\",\"es3\");";
    let mut rows = Vec::new();
    for (program, polyfill) in [
        ("inc-simple.js", "$jscomp.polyfill"),
        ("inc-advanced.js", "l"),
    ] {
        for lead in [
            "Iterator=function(){};",
            "Iterator=1;",
            "Proxy=null;",
            "delete Array.prototype.at;",
        ] {
            for (target, body, before) in [
                ("Iterator.prototype.map", &evil, ""),
                ("Iterator.prototype.map", &called, ""),
                ("Array.prototype.at", &evil, ""),
                ("Array.prototype.at", &evil, first),
            ] {
                let line = format!(
                    "{lead}\nfunction evil(){{{SETTER}}}\n{before}\nPOLYFILL(\"{target}\",function(a){{{body}}},\"es_next\",\"es3\");\n{MEMBER}"
                )
                .replace("POLYFILL", polyfill);
                rows.push((
                    format!("{program} {lead} {target} {before} {}", body.len()),
                    format!("{}\n{line}\n", data(program)),
                ));
            }
        }
    }
    rows
}

#[test]
fn a_kept_registration_is_scanned_before_members_merge() {
    assert_default_lane(&kept_registration_rows());
    assert_commonjs(&kept_registration_rows());
}

fn replaced_runtime_rows() -> Rows {
    let mut rows = Vec::new();
    for (program, polyfill, name, value) in [
        (
            "inc-simple.js",
            "$jscomp.polyfill",
            "$jscomp",
            format!("{{polyfill:{REPLACED}}}"),
        ),
        ("inc-advanced.js", "l", "l", REPLACED.to_string()),
    ] {
        for form in [
            "var NAME=VALUE;",
            "var NAME=VALUE,other=1;",
            "var {NAME}={NAME:VALUE};",
            "for(var NAME of [VALUE]);",
            "function NAME(){}",
            "var NAME;",
            "globalThis.NAME=VALUE;",
            "this.NAME=VALUE;",
            "globalThis[\"NAME\"]=VALUE;",
            "var key=\"NAME\";globalThis[key]=VALUE;",
            "[globalThis.NAME]=[VALUE];",
            "for(globalThis.NAME of [VALUE]);",
            "delete globalThis.NAME;",
            "(function(){this.NAME=VALUE})();",
            "Object.assign(globalThis,{NAME:VALUE});",
            "Object.defineProperty(globalThis,\"NAME\",{value:VALUE});",
            "Object.defineProperties(globalThis,{NAME:{value:VALUE}});",
            "const host=globalThis;host.NAME=VALUE;",
            "const host=globalThis;host[\"NAME\"]=VALUE;",
            "const host=typeof globalThis==\"object\"?globalThis:{};host.NAME=VALUE;",
            "const host=globalThis;Object.assign(host,{NAME:VALUE});",
            "const key=\"NAME\";globalThis[key]=VALUE;",
            "var host=globalThis;host.NAME=VALUE;",
            "const {globalThis:host}=globalThis;host.NAME=VALUE;",
            "Reflect.defineProperty(globalThis,\"NAME\",{value:VALUE});",
            "globalThis[pick()]=VALUE;function pick(){return \"NAME\"}",
            "this[pick()]=VALUE;function pick(){return \"NAME\"}",
            "delete globalThis[pick()];function pick(){return \"NAME\"}",
            "[globalThis[pick()]]=[VALUE];function pick(){return \"NAME\"}",
            "for(var key of [\"NAME\"])globalThis[key]=VALUE;",
            "(function(){this[pick()]=VALUE})();function pick(){return \"NAME\"}",
            "(function(host){host.NAME=VALUE})(globalThis);",
            "(function(host){host[pick()]=VALUE})(this);function pick(){return \"NAME\"}",
            "globalThis.window=globalThis;window.NAME=VALUE;",
            "globalThis.window=globalThis;window[pick()]=VALUE;function pick(){return \"NAME\"}",
            "globalThis.self=globalThis;self.NAME=VALUE;",
            "globalThis.self=globalThis;Object.assign(self,{NAME:VALUE});",
        ] {
            let line = form.replace("NAME", name).replace("VALUE", &value);
            let late = LATE.replace("POLYFILL", polyfill);
            let text = data(program);
            rows.push((
                format!("{program} late {form}"),
                format!("{text}\n{line}\n{late}\n"),
            ));
            rows.push((
                format!("{program} early {form}"),
                format!("{line}\n{text}\n"),
            ));
        }
    }
    for early in [
        "var $jscomp=Object.defineProperty({},\"polyfill\",{value:VALUE});",
        "var $jscomp={get polyfill(){return VALUE},set polyfill(x){}};",
    ] {
        rows.push((
            early.to_string(),
            format!(
                "{}\n{}\n",
                early.replace("VALUE", REPLACED),
                data("inc-simple.js")
            ),
        ));
    }
    rows
}

#[test]
fn a_replaced_runtime_is_not_taken_for_the_compilers() {
    assert_default_lane(&replaced_runtime_rows());
}

#[test]
fn a_redeclared_namespace_keeps_the_program_under_unsafe() {
    let rows: Rows = replaced_runtime_rows()
        .into_iter()
        .filter(|(label, _)| !label.contains("this") && !label.contains("globalThis"))
        .collect();
    assert_unsafe(&rows);
}

#[test]
fn a_deleted_runtime_method_is_seen_behind_an_optional_step() {
    let text = data("gen-simple.js");
    let mut rows = Vec::new();
    for path in [
        "delete $jscomp.generator.Context.prototype.yield;",
        "delete $jscomp.generator?.Context.prototype.yield;",
        "delete $jscomp.generator.Context?.prototype.yield;",
        "delete $jscomp.generator.Context.prototype?.yield;",
        "delete $jscomp?.generator?.Context?.prototype?.yield;",
        "delete $jscomp.generator.Context?.prototype[\"yield\"];",
        "delete ($jscomp?.generator).Context.prototype.yield;",
    ] {
        let call = "try{console.log(Array.from(g(2)).join())}catch(e){console.log(e.name)}";
        rows.push((path.to_string(), format!("{text}\n{path}\n{call}\n")));
    }
    assert_default_lane(&rows);
    assert_unsafe(&rows);
}

fn early_registration_rows() -> Rows {
    let mut rows = Vec::new();
    for (program, polyfill) in [
        ("inc-simple.js", "$jscomp.polyfill"),
        ("inc-advanced.js", "l"),
    ] {
        let text = data(program);
        let early = POLYFILL;
        let late = "POLYFILL(\"Iterator.prototype.zzz\",function(a){console.log(typeof helper,typeof POLYFILL);return a},\"es_next\",\"es3\");";
        for blocker in ["Math.x=1;", "Proxy=null;", "globalThis[\"a\"+1]=1;"] {
            for (label, line) in [
                ("after", format!("function helper(){{return 42}}\n{early}\n{blocker}\n{late}")),
                ("read", format!("function helper(){{return 42}}\n{early}\n{blocker}\n{late}\nconsole.log(helper());")),
            ] {
                let line = line.replace("POLYFILL", polyfill);
                rows.push((format!("{program} {label} {blocker}"), format!("{text}\n{line}\n")));
            }
        }
        let own = "try{console.log(typeof [].includes===\"function\"&&[1].includes(1))}catch(e){console.log(e.name)}";
        for change in [
            "Array.prototype.includes=function(){return \"mine\"};",
            "delete Array.prototype.includes;",
            "Array.prototype[\"includes\"]=null;",
            "console.log(Array.prototype.includes.name,Array.prototype.includes.length);",
            "console.log(JSON.stringify(Object.getOwnPropertyDescriptor(Array.prototype,\"includes\")));",
            "Object.defineProperty(Array.prototype,\"includes\",{get:function(){console.log(\"get\")},set:function(){console.log(\"set\")},configurable:true});",
            "Array.prototype.__defineGetter__(\"includes\",function(){return function(){return \"got\"}});",
        ] {
            let again = "POLYFILL(\"Array.prototype.includes\",function(a){return a?a:function(){return \"poly\"}},\"es7\",\"es3\");"
                .replace("POLYFILL", polyfill);
            rows.push((format!("{program} {change}"), format!("{text}\n{change}\n{own}\n")));
            rows.push((format!("{program} again {change}"), format!("{text}\n{change}\n{again}\n{own}\n")));
            rows.push((
                format!("{program} hoisted {change}"),
                format!("{text}\nlater();\nfunction later(){{{change}{own}}}\n"),
            ));
        }
    }
    rows
}

#[test]
fn an_early_registration_goes_without_changing_what_later_code_sees() {
    let rows = early_registration_rows();
    assert_default_lane(&rows);
    assert_unsafe(&rows);
}

#[test]
fn an_early_registration_goes_when_a_later_one_has_to_stay() {
    let text = format!(
        "{}\nMath.x=1;Array.prototype.at=null;\n{}\n",
        data("inc-simple.js"),
        "$jscomp.polyfill(\"Array.prototype.at\",function(a){return a?a:1},\"es_2022\",\"es3\");"
    );
    let code = transformed(false, false, &text);
    assert!(
        !code.contains("polyfill(\"Array.prototype.includes\""),
        "{code}"
    );
    assert!(code.contains("polyfill(\"Array.prototype.at\""), "{code}");
}

#[test]
fn a_helper_called_through_a_const_alias_of_the_global_object_is_scanned() {
    let mut rows = Vec::new();
    for call in [
        "globalThis.patch();",
        "const host=globalThis;host.patch();",
        "const host=globalThis;host[\"patch\"]();",
        "const host=globalThis,key=\"patch\";host[key]();",
    ] {
        for program in ["inc-simple.js", "inc-advanced.js"] {
            rows.push((
                format!("{program} {call}"),
                format!(
                    "{}\nfunction patch(){{{SETTER}}}\n{call}\n{MEMBER}\n",
                    data(program)
                ),
            ));
        }
    }
    assert_default_lane(&rows);
}
