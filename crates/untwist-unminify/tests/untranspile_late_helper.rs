use std::path::Path;

use untwist_core::pass::{PassCtor, PassOptions};
use untwist_core::semantic::{assume_commonjs, assume_shared_globals, SharedGlobals};
use untwist_testing::node::printed_by_node;
use untwist_testing::node_rows::{node_or_skip, printed_as_commonjs};
use untwist_testing::{transform_report, Allocator};
use untwist_unminify::notes::UNTRANSPILE_HELPER_UNTRUSTED;
use untwist_unminify::{transpile_ctors, unminify_ctors, untranspile_ctors};

const ASSIGN: &str = r#"var __assign = (this && this.__assign) || function () {
    __assign = Object.assign || function(t) {
        for (var s, i = 1, n = arguments.length; i < n; i++) {
            s = arguments[i];
            for (var p in s) if (Object.prototype.hasOwnProperty.call(s, p))
                t[p] = s[p];
        }
        return t;
    };
    return __assign.apply(this, arguments);
};
"#;

const SPREAD: &str = r#"var __defProp = Object.defineProperty;
var __defProps = Object.defineProperties;
var __getOwnPropDescs = Object.getOwnPropertyDescriptors;
var __getOwnPropSymbols = Object.getOwnPropertySymbols;
var __hasOwnProp = Object.prototype.hasOwnProperty;
var __propIsEnum = Object.prototype.propertyIsEnumerable;
var __defNormalProp = (obj, key, value) => key in obj ? __defProp(obj, key, { enumerable: true, configurable: true, writable: true, value }) : obj[key] = value;
var __spreadValues = (a, b) => {
  for (var prop in b || (b = {}))
    if (__hasOwnProp.call(b, prop))
      __defNormalProp(a, prop, b[prop]);
  if (__getOwnPropSymbols)
    for (var prop of __getOwnPropSymbols(b)) {
      if (__propIsEnum.call(b, prop))
        __defNormalProp(a, prop, b[prop]);
    }
  return a;
};
var __spreadProps = (a, b) => __defProps(a, __getOwnPropDescs(b));
"#;

const ARRAY: &str = r#"var __spreadArray = (this && this.__spreadArray) || function (to, from, pack) {
    if (pack || arguments.length === 2) for (var i = 0, l = from.length, ar; i < l; i++) {
        if (ar || !(i in from)) {
            if (!ar) ar = Array.prototype.slice.call(from, 0, i);
            ar[i] = from[i];
        }
    }
    return to.concat(ar || Array.prototype.slice.call(from));
};
"#;

const ASSIGN_USE: &str = "function make(S) { return __assign(__assign({}, S), { a: 1 }); }\n";
const SPREAD_USE: &str =
    "function make(S) { return __spreadProps(__spreadValues({}, S), { a: 1 }); }\n";
const SHOW: &str = "console.log(JSON.stringify(make({ b: 1 })));\n";
const TRY: &str = "function attempt(f) { try { return JSON.stringify(f({ b: 1 })); } catch (e) { return e.constructor.name; } }\n";

const QUIET_CALLERS: [&str; 12] = [
    "var fs = require(\"fs\");\n",
    "var cache = new Map();\ncache.set(1, 2);\n",
    "var tag = Symbol(\"k\");\n",
    "var o = { get x() { return 1; } }, y = o.x;\n",
    "console.log(\"first\");\n",
    "function early() { return 2; }\nvar two = early();\n",
    "for (var i = 0; i < 2; i++) console.log(i);\n",
    "var list = [2, 1].sort(function (a, b) { return a - b; });\n",
    "class Box { static size = [1].map((x) => x + 1).length; }\n",
    "{ function early() { return 2; } }\nconsole.log(early());\n",
    "function twice() { return 1; }\nconsole.log(twice());\nfunction twice() { return 2; }\n",
    "try { console.log(typeof later); } catch (e) { console.log(2); }\nif (Date) { function later() { return 1; } }\n",
];

const EARLY_CALLERS: [&str; 17] = [
    "console.log(attempt(make));\n",
    "function through(S) { return make(S); }\nconsole.log(attempt(through));\n",
    "var o = { get x() { return attempt(make); } };\nconsole.log(o.x);\n",
    "[1].forEach(function () { console.log(attempt(make)); });\n",
    "class Box { static size = console.log(attempt(make)); }\n",
    "var o = { toString() { return attempt(make); } };\nconsole.log(`${o}`);\n",
    "var { x = attempt(make) } = {};\nconsole.log(x);\n",
    "exports.make = make;\nconsole.log(attempt(exports.make));\n",
    "var o = { make };\nconsole.log(attempt(o[\"ma\" + \"ke\"]));\n",
    "try { __assign({}, {}); } catch (e) { console.log(e.constructor.name); }\ntry { __spreadValues({}, {}); } catch (e) { console.log(e.constructor.name); }\n",
    "{ function inner(S) { return make(S); }\nconsole.log(attempt(inner)); }\n",
    "if (Date) { function inner(S) { return make(S); } }\nconsole.log(attempt(inner));\n",
    "switch (1) { case 1: function inner(S) { return make(S); } }\nconsole.log(attempt(inner));\n",
    "label: { function inner(S) { return make(S); } }\nconsole.log(attempt(inner));\n",
    "function twice(S) { return 1; }\nfunction twice(S) { return make(S); }\nconsole.log(attempt(twice));\n",
    "var twice = 1;\nfunction twice(S) { return make(S); }\nconsole.log(twice);\nvar held = make;\nconsole.log(attempt(held));\n",
    "console.log(attempt(function (S) { return outer(S); }));\nfunction outer(S) { return inner(S); function inner(S) { return make(S); } }\n",
];

#[derive(Clone, Copy)]
enum Kind {
    CommonJs,
    Script,
    SharedScript,
}

fn ctors<'a>() -> Vec<PassCtor<'a>> {
    let mut ctors = transpile_ctors();
    ctors.extend(unminify_ctors());
    ctors.extend(untranspile_ctors());
    ctors
}

fn run(source: &str, unsafe_transforms: bool, kind: Kind) -> String {
    let _commonjs = assume_commonjs(matches!(kind, Kind::CommonJs).then_some(source));
    let shared = matches!(kind, Kind::SharedScript).then(|| SharedGlobals {
        other_scripts: true,
        ..SharedGlobals::default()
    });
    let _shared = assume_shared_globals(shared);
    let alloc = Allocator::default();
    let options = PassOptions {
        unsafe_transforms,
        extended: true,
        ..PassOptions::default()
    };
    transform_report(&alloc, source, &ctors(), options).0
}

fn converted(code: &str) -> bool {
    code.contains("...S")
}

fn assert_commonjs_agrees(source: &str, code: &str) {
    let Some(node) = node_or_skip() else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let print = |text: &str| printed_as_commonjs(&node, Path::new(dir.path()), text).unwrap();
    assert_eq!(print(source), print(code), "{source}\n{code}");
}

fn helpers() -> [(&'static str, &'static str); 2] {
    [(ASSIGN, ASSIGN_USE), (SPREAD, SPREAD_USE)]
}

fn wrapped(body: &str) -> String {
    format!("(function (exports) {{\n{body}}})({{}});\n")
}

#[test]
fn a_helper_after_code_that_cannot_reach_it_converts() {
    for (helper, user) in helpers() {
        for front in QUIET_CALLERS {
            let source = format!("{front}{helper}{user}{SHOW}");
            for kind in [Kind::CommonJs, Kind::Script] {
                let code = run(&source, true, kind);
                assert!(converted(&code), "{front}\n{code}");
                assert_commonjs_agrees(&source, &code);
            }
        }
    }
}

#[test]
fn a_helper_inside_a_function_after_running_code_converts() {
    for front in QUIET_CALLERS {
        let source = wrapped(&format!("{front}{SPREAD}{SPREAD_USE}{SHOW}"));
        let code = run(&source, true, Kind::Script);
        assert!(converted(&code), "{front}\n{code}");
        assert_commonjs_agrees(&source, &code);
    }
}

#[test]
fn a_helper_the_code_in_front_can_call_stays() {
    for (helper, user) in helpers() {
        for front in EARLY_CALLERS {
            let body = format!("{TRY}{front}{helper}{user}{SHOW}");
            for source in [body.clone(), wrapped(&body)] {
                for kind in [Kind::CommonJs, Kind::Script] {
                    for unsafe_transforms in [false, true] {
                        let code = run(&source, unsafe_transforms, kind);
                        assert!(!converted(&code), "{front}\n{code}");
                        assert_commonjs_agrees(&source, &code);
                    }
                }
            }
        }
    }
}

#[test]
fn a_front_declarator_of_the_same_statement_counts() {
    let helper = ASSIGN.trim_start_matches("var ");
    for (front, converts) in [
        ("cache = new Map()", true),
        ("early = attempt(make)", false),
    ] {
        let source = format!("{TRY}var {front}, {helper}{ASSIGN_USE}{SHOW}");
        let code = run(&source, true, Kind::CommonJs);
        assert_eq!(converted(&code), converts, "{code}");
        assert_commonjs_agrees(&source, &code);
    }
}

#[test]
fn a_second_write_eval_or_with_keeps_the_helper() {
    let other = "function () { return { other: 1 }; }";
    for front in [
        format!("console.log(1);\n__assign = {other};\n"),
        format!("console.log(1);\nfunction swap() {{ __assign = {other}; }}\nsetTimeout(swap);\n"),
        "eval(\"try { make({}); } catch (e) { console.log(e.constructor.name); }\");\n".to_string(),
        "with ({ x: 1 }) { console.log(x); }\n".to_string(),
    ] {
        let source = format!("{front}{ASSIGN}{ASSIGN_USE}{SHOW}");
        for unsafe_transforms in [false, true] {
            let code = run(&source, unsafe_transforms, Kind::CommonJs);
            assert!(!converted(&code), "{front}\n{code}");
            assert_commonjs_agrees(&source, &code);
        }
    }
}

#[test]
fn a_helper_this_may_hold_after_running_code_stays() {
    let other = "function () { return { other: 1 }; }";
    for front in [
        format!("console.log(1);\nthis.__assign = {other};\n"),
        format!("console.log(1);\nexports.__assign = {other};\n"),
        format!("console.log(1);\nObject.defineProperty(exports, \"__assign\", {{ value: {other} }});\n"),
        format!("console.log(1);\nObject.assign(exports, {{ [\"__as\" + \"sign\"]: {other} }});\n"),
        format!("console.log(1);\nvar out = module;\nout.exports[\"__as\" + \"sign\"] = {other};\n"),
        format!("console.log(1);\narguments[0][\"__as\" + \"sign\"] = {other};\n"),
    ] {
        let source = format!("{front}{ASSIGN}{ASSIGN_USE}{SHOW}");
        let code = run(&source, true, Kind::CommonJs);
        assert!(!converted(&code), "{front}\n{code}");
        assert_commonjs_agrees(&source, &code);
    }
}

#[test]
fn a_script_keeps_a_helper_its_front_reaches_through_the_global_object() {
    for front in [
        "console.log(attempt(globalThis.make));\n",
        "globalThis.window = globalThis;\nconsole.log(attempt(window[\"make\"]));\n",
        "var root = globalThis;\nconsole.log(attempt(root[\"ma\" + \"ke\"]));\n",
        "var root = this;\nconsole.log(attempt(root[\"ma\" + \"ke\"]));\n",
        "(0, eval)(\"console.log(attempt(make))\");\n",
        "new Function(\"console.log(attempt(make))\")();\n",
        "(0, eval)(\"console.log(attempt(m\\\\u0061ke))\");\n",
        "var text = String.fromCharCode(109, 97, 107, 101);\nconsole.log(attempt(new Function(\"return \" + text)()));\n",
        "var text = String.fromCharCode(109, 97, 107, 101);\nconsole.log(attempt((0, eval)(text)));\n",
        "var text = String.fromCharCode(109, 97, 107, 101);\nconsole.log(attempt(attempt.constructor(\"return \" + text)()));\n",
        "var text = String.fromCharCode(109, 97, 107, 101);\nconsole.log(attempt(attempt[\"constructor\"](\"return \" + text)()));\n",
        "var text = String.fromCharCode(109, 97, 107, 101);\nvar { constructor: Build } = attempt;\nconsole.log(attempt(Build(\"return \" + text)()));\n",
        "var text = String.fromCharCode(109, 97, 107, 101);\nvar Build;\n({ constructor: Build } = attempt);\nconsole.log(attempt(Build(\"return \" + text)()));\n",
        "function call() { return this[\"ma\" + \"ke\"]; }\nconsole.log(attempt(globalThis.call()));\n",
        "function call() { return this[\"ma\" + \"ke\"]; }\nfunction through() { return this.call(); }\nconsole.log(attempt(through()));\n",
    ] {
        let source = format!("{TRY}{front}{SPREAD}{SPREAD_USE}{SHOW}");
        for unsafe_transforms in [false, true] {
            let code = run(&source, unsafe_transforms, Kind::Script);
            assert!(!converted(&code), "{front}\n{code}");
            if let Some(expected) = printed_by_node(&source) {
                assert_eq!(printed_by_node(&code), Some(expected), "{front}\n{code}");
            }
        }
    }
}

const EXTENDS: &str = r#"var __extends = (this && this.__extends) || (function () {
    var extendStatics = function (d, b) {
        extendStatics = Object.setPrototypeOf || function (d, b) { d.__proto__ = b; };
        return extendStatics(d, b);
    };
    return function (d, b) {
        extendStatics(d, b);
        function __() { this.constructor = d; }
        d.prototype = b === null ? Object.create(b) : (__.prototype = b.prototype, new __());
    };
})();
"#;

const CREATE_BINDING: &str = r#"var __createBinding = (this && this.__createBinding) || (Object.create ? (function (o, m, k, k2) {
    if (k2 === undefined) k2 = k;
    Object.defineProperty(o, k2, { enumerable: true, get: function () { return m[k]; } });
}) : (function (o, m, k, k2) { o[k2 === undefined ? k : k2] = m[k]; }));
"#;

#[test]
fn a_helper_behind_typescripts_other_helpers_converts_in_a_script() {
    for front in [EXTENDS, CREATE_BINDING] {
        let source = format!("{front}{ASSIGN}{ASSIGN_USE}{SHOW}");
        for kind in [Kind::CommonJs, Kind::Script] {
            let code = run(&source, true, kind);
            assert!(converted(&code), "{code}");
            assert_commonjs_agrees(&source, &code);
        }
    }
}

#[test]
fn a_script_beside_other_scripts_keeps_a_helper_after_running_code() {
    let source = format!("console.log(1);\n{SPREAD}{SPREAD_USE}{SHOW}");
    let code = run(&source, true, Kind::SharedScript);
    assert!(!converted(&code), "{code}");
    let code = run(&wrapped(&source), true, Kind::SharedScript);
    assert!(converted(&code), "{code}");
}

#[test]
fn an_exported_function_another_module_can_call_early_keeps_its_helper() {
    let exported = format!("console.log(1);\n{SPREAD}export {SPREAD_USE}");
    let named = format!("console.log(1);\n{SPREAD}{SPREAD_USE}export {{ make as other }};\n");
    let default = format!("console.log(1);\n{SPREAD}export default {SPREAD_USE}");
    for source in [exported, named, default] {
        for (import, converts) in [
            ("", true),
            ("import fs from \"node:fs\";\n", true),
            ("import x from \"./x.js\";\n", false),
            ("export * from \"./x.js\";\n", false),
        ] {
            let source = format!("{import}{source}");
            let code = run(&source, true, Kind::Script);
            assert_eq!(converted(&code), converts, "{source}\n{code}");
        }
    }
}

#[test]
fn an_exported_declaration_that_calls_the_user_early_keeps_the_helper() {
    for front in [
        "export var early = attempt(make);\n",
        "export class Box { static early = attempt(make); }\n",
    ] {
        let source = format!("{TRY}{front}{SPREAD}export {SPREAD_USE}");
        for unsafe_transforms in [false, true] {
            let code = run(&source, unsafe_transforms, Kind::Script);
            assert!(!converted(&code), "{front}\n{code}");
        }
    }
}

#[test]
fn literal_sources_after_running_code_convert_only_under_unsafe() {
    let user = "function run(a, b) { return __spreadArray([a], [b], false).length; }\n";
    for (early, unsafe_transforms, converts) in [
        ("", true, true),
        ("", false, false),
        ("console.log(run(1, 2));\n", true, false),
    ] {
        let front = format!("console.log(1);\ntry {{ {early} }} catch (e) {{ console.log(2); }}\n");
        let body = format!("{front}{ARRAY}{user}console.log(run(1, 2));\n");
        let code = run(
            &format!("{body}export {{}};\n"),
            unsafe_transforms,
            Kind::Script,
        );
        assert_eq!(code.contains("[a, b].length"), converts, "{code}");
        assert_commonjs_agrees(&body, &code.replace("export {};", ""));
    }
}

fn leaves_a_helper_unproved(source: &str) -> bool {
    let options = PassOptions {
        unsafe_transforms: true,
        extended: true,
        ..PassOptions::default()
    };
    let report = transform_report(&Allocator::default(), source, &ctors(), options).1;
    report
        .notes
        .iter()
        .any(|note| note.message == UNTRANSPILE_HELPER_UNTRUSTED)
}

#[test]
fn an_alias_is_proved_only_beside_a_late_helper() {
    let running = "import \"node:fs\";\nconsole.log(1);\n";
    let alias =
        "const define = Object.defineProperty;\nconsole.log(define({}, \"a\", { value: 1 }).a);\n";
    assert!(leaves_a_helper_unproved(&format!("{running}{alias}")));
    assert!(!leaves_a_helper_unproved(&format!(
        "{running}{SPREAD}{SPREAD_USE}{SHOW}"
    )));
}

const TRY_NAME: &str = "function attempt(f) { try { return JSON.stringify(f({ b: 1 })); } catch (e) { return e.name; } }\n";

const LABELLED_USERS: [(&str, &str); 3] = [
    ("later: function make(S) {", "}"),
    ("first: second: function make(S) {", "}"),
    (
        "later: function make(S) { return inner(S); }\nfirst: second: function inner(S) {",
        "}",
    ),
];

#[test]
fn a_labelled_function_the_code_in_front_calls_keeps_the_helper() {
    let uses = [
        (ASSIGN, "return __assign(__assign({}, S), { a: 1 });"),
        (
            SPREAD,
            "return __spreadProps(__spreadValues({}, S), { a: 1 });",
        ),
    ];
    for (helper, call) in uses {
        for (open, close) in LABELLED_USERS {
            for (front, converts) in [
                ("console.log(attempt(make));\n", false),
                ("console.log(1);\n", true),
            ] {
                let body = format!("{TRY_NAME}{front}{helper}{open} {call} {close}\n{SHOW}");
                for source in [body.clone(), wrapped(&body)] {
                    if !converts || source == body {
                        let code = run(&source, true, Kind::CommonJs);
                        assert_eq!(converted(&code), converts, "{source}\n{code}");
                        assert_commonjs_agrees(&source, &code);
                    }
                }
            }
        }
    }
}

#[test]
fn functions_in_front_in_blocks_and_behind_labels_are_followed() {
    for front in [
        "{ later: function inner(S) { return make(S); }\nconsole.log(attempt(inner)); }\n",
        "if (Date) function inner(S) { return make(S); }\nconsole.log(attempt(inner));\n",
        "switch (1) { case 1: later: function inner(S) { return make(S); } }\nconsole.log(attempt(inner));\n",
        "(function () { return attempt(inner); first: second: function inner(S) { return make(S); } })();\n",
        "first: second: function inner(S) { return make(S); }\nconsole.log(attempt(inner));\n",
    ] {
        for (helper, user) in helpers() {
            let source = format!("{TRY_NAME}{front}{helper}{user}{SHOW}");
            let code = run(&source, true, Kind::CommonJs);
            assert!(!converted(&code), "{source}\n{code}");
            assert_commonjs_agrees(&source, &code);
        }
    }
}

fn assert_script_keeps(front: &str, back: &str) {
    for (helper, user) in helpers() {
        let source = format!("{TRY_NAME}{front}{helper}{user}{back}{SHOW}");
        let code = run(&source, true, Kind::Script);
        assert!(!converted(&code), "{source}\n{code}");
        if let Some(expected) = printed_by_node(&source) {
            assert_eq!(printed_by_node(&code), Some(expected), "{front}\n{code}");
        }
    }
}

#[test]
fn a_name_read_off_this_in_front_keeps_a_script_helper() {
    for front in [
        "console.log(attempt((this && this.make)));\n",
        "var held = (this && this.make) || 1;\nconsole.log(attempt(held));\n",
        "(function () { var make = (this && this.make) || 1; console.log(attempt(make)); })();\n",
        "var root = (this && this.globalThis) || 1;\nconsole.log(attempt(root[\"ma\" + \"ke\"]));\n",
        "var self = (this && this.self) || globalThis;\nconsole.log(attempt(self[\"ma\" + \"ke\"]));\n",
        "var text = String.fromCharCode(109, 97, 107, 101);\nvar Function = (this && this.Function) || 1;\nconsole.log(attempt(Function(\"return \" + text)()));\n",
        "var text = String.fromCharCode(109, 97, 107, 101);\nconsole.log(attempt(globalThis.Function(\"return \" + text)()));\n",
        "var text = String.fromCharCode(109, 97, 107, 101);\nconsole.log(attempt(globalThis.eval(text)));\n",
    ] {
        assert_script_keeps(front, "");
    }
}

#[test]
fn this_held_in_front_keeps_a_script_helper() {
    for front in [
        "var held = this;\nconsole.log(attempt(held[\"ma\" + \"ke\"]));\n",
        "console.log(attempt((function () { return this; })()[\"ma\" + \"ke\"]));\n",
    ] {
        assert_script_keeps(front, "");
    }
}

#[test]
fn strings_that_can_spell_a_code_runner_keep_a_script_helper() {
    for front in [
        "var text = String.fromCharCode(109, 97, 107, 101);\nvar key = \"constructor\";\nconsole.log(attempt(attempt[key](\"return \" + text)()));\n",
        "var text = \"return m\\\\u0061ke\";\nvar key = \"construct\" + \"or\";\nconsole.log(attempt(attempt[key](text)()));\n",
    ] {
        assert_script_keeps(front, "");
    }
}

#[test]
fn a_function_reached_by_name_is_read_for_what_it_reaches() {
    let other = "function () { return { other: 1 }; }";
    let setup = format!("function setup() {{ globalThis[\"__as\" + \"sign\"] = {other}; }}\n");
    let source = format!("globalThis.setup();\n{ASSIGN}{ASSIGN_USE}{setup}{SHOW}");
    let code = run(&source, true, Kind::Script);
    assert!(!converted(&code), "{code}");
}

#[test]
fn a_key_on_exports_the_scan_cannot_read_keeps_the_this_form() {
    let other = "{ value: function () { return { other: 1 }; } }";
    let key = "var key = [\"__as\", \"sign\"].join(\"\");\n";
    for (front, converts) in [
        (
            format!("Object.defineProperty(exports, key, {other});\n"),
            false,
        ),
        (
            format!("Object.defineProperty(module.exports, key, {other});\n"),
            false,
        ),
        (
            format!("Object.defineProperty(exports, `${{key}}`, {other});\n"),
            false,
        ),
        (
            format!("Object.defineProperties(exports, {{ [key]: {other} }});\n"),
            false,
        ),
        (
            format!("Reflect.defineProperty(exports, key, {other});\n"),
            false,
        ),
        (
            format!("Object.assign(module.exports, {{ [key]: {other}.value }});\n"),
            false,
        ),
        (
            format!("Object.defineProperty(exports, \"other\", {other});\n"),
            true,
        ),
        (
            "Object.defineProperty(exports, Symbol.toStringTag, { value: \"Module\" });\n"
                .to_string(),
            true,
        ),
    ] {
        let source = format!("{key}{front}{ASSIGN}{ASSIGN_USE}{SHOW}");
        let code = run(&source, true, Kind::CommonJs);
        assert_eq!(converted(&code), converts, "{front}\n{code}");
        assert_commonjs_agrees(&source, &code);
    }
}

#[test]
fn the_name_of_an_objects_class_read_in_front_does_not_keep_the_helper() {
    for (front, converts) in [
        (
            "try { null.x; } catch (e) { console.log(e.constructor.name); }\n",
            true,
        ),
        ("console.log([].constructor.constructor.name);\n", false),
        ("console.log([].constructor.length);\n", false),
        ("[].constructor.name = 1;\n", false),
    ] {
        for (helper, user) in helpers() {
            let source = format!("{front}{helper}{user}{SHOW}");
            let code = run(&source, true, Kind::Script);
            assert_eq!(converted(&code), converts, "{front}\n{code}");
        }
    }
}

#[test]
fn a_prototype_set_on_exports_in_front_keeps_the_this_form() {
    let named = "{ __assign: function () { return { other: 1 }; } }";
    let spelled = "{ [[\"__as\", \"sign\"].join(\"\")]: function () { return { other: 1 }; } }";
    for held in [named, spelled] {
        for front in [
            format!("exports.__proto__ = {held};\n"),
            format!("module.exports.__proto__ = {held};\n"),
            format!("exports.other = exports.__proto__ = {held};\n"),
            format!("exports[\"__proto__\"] = {held};\n"),
            format!("Object.setPrototypeOf(exports, {held});\n"),
            format!("Reflect.setPrototypeOf(module.exports, {held});\n"),
        ] {
            let source = format!("{front}{ASSIGN}{ASSIGN_USE}{SHOW}");
            let code = run(&source, true, Kind::CommonJs);
            assert!(!converted(&code), "{front}\n{code}");
            assert_commonjs_agrees(&source, &code);
        }
    }
}
