mod common;

use std::time::Duration;

use common::{parse, Work};
use oxc_allocator::Allocator;
use oxc_ast::ast::Program;
use untwist_testing::work::fewest;
use untwist_unpack::strict::{mark_from_inputs, mark_strict_sources};
use untwist_unpack::{unpack_program, Bundle, BundleKind};

const SMALL: usize = 1_000;
const LARGE: usize = 8_000;
const GROWTH_BOUND: u64 = 3;
const RUNS: usize = 5;
const FLOOR: Duration = Duration::from_micros(200);
const UNREAD_NAMES: usize = 40;

const WEBPACK_HEAD: &str = "(function (modules) {
  var cache = {};
  function __webpack_require__(id) {
    if (cache[id]) return cache[id].exports;
    var module = cache[id] = { exports: {} };
    modules[id].call(module.exports, module, module.exports, __webpack_require__);
    return module.exports;
  }
  return __webpack_require__(0);
})([
";
const BROWSERIFY_HEAD: &str = "(function e(t,n,r){function s(o,u){if(!n[o]){if(!t[o]){var a=typeof require==\"function\"&&require;if(!u&&a)return a(o,!0);if(i)return i(o,!0);var f=new Error(\"Cannot find module '\"+o+\"'\");throw f.code=\"MODULE_NOT_FOUND\",f}var l=n[o]={exports:{}};t[o][0].call(l.exports,function(e){var n=t[o][1][e];return s(n?n:e)},l,l.exports,e,t,n,r)}return n[o].exports}var i=typeof require==\"function\"&&require;for(var o=0;o<r.length;o++)s(r[o]);return s})({
";

fn unread_names() -> String {
    (0..UNREAD_NAMES)
        .map(|name| format!("var unread{name} = {name}; "))
        .collect()
}

fn strict_webpack(modules: usize) -> String {
    let factories: Vec<String> = (0..modules)
        .map(|index| {
            format!("function (module, exports, __webpack_require__) {{ \"use strict\"; exports.id = {index}; }}")
        })
        .collect();
    format!("{WEBPACK_HEAD}{}\n]);\n", factories.join(",\n"))
}

fn unread_webpack(modules: usize) -> String {
    let body = unread_names();
    let factories: Vec<String> = (0..modules)
        .map(|index| {
            format!(
                "function (module, exports, __webpack_require__) {{ {body}exports.id = {index}; }}"
            )
        })
        .collect();
    format!("{WEBPACK_HEAD}{}\n]);\n", factories.join(",\n"))
}

fn unread_browserify(modules: usize) -> String {
    let body = unread_names();
    let factories: Vec<String> = (0..modules)
        .map(|index| {
            format!("{index}: [function (require, module, exports) {{ {body}exports.id = {index}; }}, {{}}]")
        })
        .collect();
    format!(
        "{BROWSERIFY_HEAD}{}\n}}, {{}}, [0]);\n",
        factories.join(",\n")
    )
}

fn assert_linear(work: impl Fn(usize) -> Work) {
    let small = work(SMALL).at_least(FLOOR);
    let large = work(LARGE);
    let ratio = (LARGE / SMALL) as u64;
    assert!(
        large < small * ratio * GROWTH_BOUND,
        "{SMALL} modules took {small}, {LARGE} took {large}: {:.1} times for {ratio} times the modules",
        large.ratio_to(small)
    );
}

fn marking_work(modules: usize, mark: fn(&Program<'_>, &mut Bundle<'_>)) -> Work {
    let alloc = Allocator::default();
    let source = strict_webpack(modules);
    let program = parse(&alloc, &source);
    let mut bundle = unpack_program(&alloc, &program).expect("a webpack bundle");
    for module in bundle.modules.values_mut() {
        module.strict_source = false;
    }
    let spent = fewest(RUNS, || mark(&program, &mut bundle));
    let marked = bundle
        .modules
        .values()
        .filter(|module| module.strict_source)
        .count();
    assert_eq!(marked, modules);
    spent
}

fn unpacking_work(source: &str, kind: BundleKind, modules: usize) -> Work {
    let alloc = Allocator::default();
    let program = parse(&alloc, source);
    fewest(RUNS, || {
        let bundle = unpack_program(&alloc, &program).expect("a bundle");
        assert_eq!(bundle.kind, kind);
        assert!(bundle.modules.len() >= modules);
    })
}

#[test]
fn marking_strict_sources_grows_linearly_with_the_strict_modules() {
    assert_linear(|modules| marking_work(modules, mark_strict_sources));
}

#[test]
fn marking_from_inputs_grows_linearly_with_the_strict_modules() {
    assert_linear(|modules| {
        marking_work(modules, |program, bundle| {
            mark_from_inputs(std::slice::from_ref(program), bundle)
        })
    });
}

#[test]
fn unread_names_in_webpack_modules_are_checked_in_linear_work() {
    assert_linear(|modules| unpacking_work(&unread_webpack(modules), BundleKind::Webpack, modules));
}

#[test]
fn unread_names_in_browserify_modules_are_checked_in_linear_work() {
    assert_linear(|modules| {
        unpacking_work(&unread_browserify(modules), BundleKind::Browserify, modules)
    });
}
