use untwist::{Options, Pipeline};
use untwist_testing::node::printed_by_node;

const HELPERS: &str = r#""use strict";
var __assign = (this && this.__assign) || function () {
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
var __defProp = Object.defineProperty;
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

const SHOW: &str = "const show = (o) => Reflect.ownKeys(o).map((k) => { const d = Object.getOwnPropertyDescriptor(o, k); return k + (d.get ? \"get\" + d.get.call(o) : d.set ? \"set\" : typeof d.value === \"function\" ? d.value.name : d.value); }).join();";

const BRACKETED: [(&str, &str); 9] = [
    (
        "__assign(__assign({}, S), { a: 1, d: 1, a: 2 })",
        r#"{...S,["a"]:1,d:1,a:2}"#,
    ),
    (
        "__assign(__assign(__assign(__assign({}, S), { a: 1 }), Q), { a: 2 })",
        r#"{...S,["a"]:1,...Q,a:2}"#,
    ),
    (
        "__assign(__assign({}, S), { a: 1, d: 1 }, { a: 2 })",
        r#"{...S,["a"]:1,d:1,a:2}"#,
    ),
    (
        "__spreadProps(__spreadValues({}, S), { a: 1, d: 1, a: 2 })",
        r#"{...S,["a"]:1,d:1,a:2}"#,
    ),
    (
        "__spreadProps(__spreadValues({}, S), { get a() { return 1; }, d: 1 })",
        r#"{...S,get["a"](){return 1},d:1}"#,
    ),
    (
        "__assign(__assign({}, S), { \"q r\": 1, d: 1, \"q r\": 2 })",
        r#"{...S,["q r"]:1,d:1,"q r":2}"#,
    ),
    (
        "__assign(__assign({}, S), { 1.5: 1, d: 1, 1.5: 2 })",
        "{...S,[1.5]:1,d:1,1.5:2}",
    ),
    (
        "__assign(__assign({}, S), { a() {}, d: 1, a: 2 })",
        r#"{...S,["a"](){},d:1,a:2}"#,
    ),
    (
        "__assign(__assign({}, S), { a: 1, d: 1, e: 1, a: 2, d: 2 })",
        r#"{...S,["a"]:1,d:1,e:1,a:2,d:2}"#,
    ),
];

const PLAIN: [(&str, &str); 5] = [
    (
        "__assign(__assign({}, S), { a: 1, d: 1 })",
        "{...S,a:1,d:1}",
    ),
    (
        "__assign(__assign({}, S), { 7: 1, d: 1, 7: 2 })",
        "{...S,7:1,d:1,7:2}",
    ),
    (
        "__assign({ x: 1 }, S, { a: 1, d: 1, a: 2 })",
        "{x:1,...S,a:1,d:1,a:2}",
    ),
    (
        "__assign({}, { ...S, a: 1, d: 1, a: 2 })",
        "{...S,a:1,d:1,a:2}",
    ),
    (
        "__spreadProps(__spreadValues({}, S), { d: 1, get a() { return 1; } })",
        "{...S,d:1,get a(){return 1}}",
    ),
];

const LEFT: [&str; 2] = [
    "__assign({ x: 1 }, { ...S, a: 1, d: 1, a: 2 })",
    "__spreadProps({ x: 1 }, { ...S, get a() { return 1; }, d: 1 })",
];

fn program(call: &str) -> String {
    format!("{HELPERS}{SHOW}\nfunction make(S, Q) {{ return {call}; }}\nconsole.log(show(make({{ b: 1 }}, {{ c: 1 }})));\n")
}

fn rewritten(source: &str) -> String {
    let options = Options {
        unsafe_transforms: true,
        ..Options::default()
    };
    Pipeline::new(options).run(source).code().to_string()
}

fn packed(text: &str) -> String {
    text.chars()
        .filter(|character| !character.is_whitespace() && *character != ';')
        .collect()
}

fn assert_same_object(source: &str, output: &str) {
    let Some(expected) = printed_by_node(source) else {
        return;
    };
    assert_eq!(printed_by_node(output), Some(expected), "{output}");
}

fn assert_written_as(call: &str, literal: &str) {
    let source = program(call);
    let output = rewritten(&source);
    assert!(
        packed(&output).contains(&packed(literal)),
        "{call}\n{output}"
    );
    assert_same_object(&source, &output);
}

#[test]
fn a_spread_helper_becomes_a_literal_v8_lists_in_the_helpers_order() {
    for (call, literal) in BRACKETED {
        assert_written_as(call, literal);
    }
}

#[test]
fn a_spread_helper_v8_lists_alike_gets_no_brackets() {
    for (call, literal) in PLAIN {
        assert_written_as(call, literal);
    }
}

#[test]
fn a_spread_helper_whose_order_no_brackets_give_stays() {
    for call in LEFT {
        let source = program(call);
        let output = rewritten(&source);
        let helper = &call[..call.find('(').map_or(0, |at| at + 1)];
        let body = &output[output.find("function make").unwrap_or(0)..];
        assert!(body.contains(helper), "{call}\n{output}");
        assert_same_object(&source, &output);
    }
}

#[test]
fn a_second_run_keeps_the_brackets_of_a_spread_helper() {
    for (call, literal) in BRACKETED {
        let source = program(call);
        let first = rewritten(&source);
        let second = rewritten(&first);
        assert!(
            packed(&second).contains(&packed(literal)),
            "{call}\n{second}"
        );
        assert_same_object(&source, &second);
    }
}

#[test]
fn an_accessor_a_helper_reads_does_not_become_an_accessor_of_the_literal() {
    for call in [
        "__assign(__assign({}, S), { get a() { return 1; }, d: 1 })",
        "__spreadValues(__spreadValues({}, S), { get a() { return 1; }, d: 1 })",
        "__assign({}, { set a(v) {}, d: 1 })",
    ] {
        let source = program(call);
        assert_same_object(&source, &rewritten(&source));
    }
}

const JOINED_ACCESSORS: [&str; 5] = [
    "__spreadProps(__spreadProps({}, { get c() { return 1; } }), { set c(v) {} })",
    "__spreadProps(__spreadProps({}, { set c(v) {} }), { get c() { return 1; } })",
    "__spreadProps(__spreadProps({}, { get c() { return 1; }, set c(v) {} }), { get c() { return 2; } })",
    "__spreadProps(__spreadProps({}, { get [\"c\"]() { return 1; } }), { d: 1, set \"c\"(v) {} })",
    "__spreadProps(__spreadProps({}, { get [Object.keys(Q)[0]]() { return 1; } }), { set c(v) {} })",
];

const SEPARATE_ACCESSORS: [&str; 3] = [
    "__spreadProps(__spreadProps({}, { get c() { return 1; } }), { get c() { return 2; } })",
    "__spreadProps({}, { get c() { return 1; }, set c(v) {} })",
    "__spreadProps(__spreadProps({}, { get c() { return 1; } }), { set d(v) {} })",
];

fn accessor_program(call: &str) -> String {
    format!("{HELPERS}function make(S, Q) {{ return {call}; }}\nconst own = Object.getOwnPropertyDescriptor(make({{ b: 1 }}, {{ c: 1 }}), \"c\");\nconsole.log(typeof own.get, typeof own.set, own.get && own.get());\n")
}

#[test]
fn a_later_accessor_that_replaces_its_counterpart_keeps_the_helper_call() {
    for call in JOINED_ACCESSORS {
        let source = accessor_program(call);
        assert_same_object(&source, &rewritten(&source));
    }
}

#[test]
fn accessors_that_join_no_counterpart_become_a_literal() {
    for call in SEPARATE_ACCESSORS {
        let source = accessor_program(call);
        let output = rewritten(&source);
        assert!(!output.contains("__spreadProps("), "{call}\n{output}");
        assert_same_object(&source, &output);
    }
}
