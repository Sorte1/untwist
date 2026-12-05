use oxc_allocator::Allocator;
use oxc_parser::Parser;
use oxc_semantic::SemanticBuilder;
use oxc_span::{SourceType, Span};
use rustc_hash::FxHashMap;

use super::{points_to_dump, points_to_sites};

fn with_program<T>(
    source: &str,
    run: impl FnOnce(&oxc_ast::ast::Program<'_>, &oxc_semantic::Scoping) -> T,
) -> T {
    let alloc = Allocator::default();
    let parsed = Parser::new(&alloc, source, SourceType::cjs()).parse();
    let semantic = SemanticBuilder::new().build(&parsed.program).semantic;
    let scoping = semantic.into_scoping();
    run(&parsed.program, &scoping)
}

fn site_texts(source: &str) -> Vec<String> {
    with_program(source, |program, scoping| {
        points_to_sites(program, scoping, &FxHashMap::default(), &[])
            .iter()
            .map(|site| source[site.span().start as usize..site.span().end as usize].to_string())
            .collect()
    })
}

fn dump(source: &str, shuffle: Option<u64>) -> String {
    with_program(source, |program, scoping| {
        points_to_dump(
            program,
            scoping,
            &FxHashMap::default(),
            (Span::new(0, source.len() as u32), shuffle),
        )
    })
}

#[test]
fn a_store_through_an_alias_of_a_prototype_is_a_site() {
    let sites = site_texts("var P = Array.prototype; P.push = function () {};");
    assert_eq!(sites, ["P.push"]);
}

#[test]
fn a_store_into_a_program_object_is_not_a_site() {
    let sites = site_texts("var o = {}; var p = o; p.push = 1; p[k] = 2;");
    assert!(sites.is_empty(), "{sites:?}");
}

#[test]
fn a_prototype_passed_to_a_helper_reaches_its_parameter() {
    let sites = site_texts(
        "function put(o, k, v) { o[k] = v; } put(String.prototype, 'x', 1); put({}, 'y', 2);",
    );
    assert_eq!(sites, ["o[k]"]);
}

#[test]
fn a_map_from_a_helper_is_tracked_per_allocation() {
    let sites =
        site_texts("function mk() { return new Map(); } var m = mk(); m.set(a, b); m[c] = 1;");
    assert!(sites.is_empty(), "{sites:?}");
}

#[test]
fn a_define_property_through_a_bound_alias_is_a_site() {
    let sites =
        site_texts("var d = Object.defineProperty; d(Array.prototype, 'push', { value: 1 });");
    assert_eq!(sites.len(), 1, "{sites:?}");
}

#[test]
fn a_definer_called_through_call_is_a_site() {
    let sites = site_texts(
        "var d = Object.defineProperty; d.call(null, Array.prototype, 'shift', { value: 1 });",
    );
    assert_eq!(sites.len(), 1, "{sites:?}");
}

#[test]
fn an_escaped_function_parameter_may_hold_an_escaped_builtin() {
    let sites =
        site_texts("function f(o) { o.push = 1; } window.handler = f; host(Array.prototype);");
    assert_eq!(sites, ["o.push"]);
}

#[test]
fn an_escaped_function_parameter_holds_no_builtin_that_stayed_inside() {
    let sites = site_texts("function f(o) { o.push = 1; } window.handler = f;");
    assert!(sites.is_empty(), "{sites:?}");
}

#[test]
fn a_method_call_binds_this_to_its_receiver_only() {
    let sites = site_texts(
        "(function () { var o = { m: function (k) { this[k] = 1; } }; o.m(host()); })();",
    );
    assert!(sites.is_empty(), "{sites:?}");
}

#[test]
fn a_detached_method_call_binds_this_to_the_global_object() {
    let sites = site_texts(
        "(function () { var o = { m: function (k) { this[k] = 1; } }; var g = o.m; g(host()); })();",
    );
    assert_eq!(sites, ["this[k]"]);
}

#[test]
fn a_getter_runs_with_an_inheriting_receiver() {
    let sites = site_texts(
        "(function () { var p = { get g() { this.t.push = 1; } }; var a = Object.create(p); a.t = Array.prototype; a.g; })();",
    );
    assert_eq!(sites, ["this.t.push"]);
}

#[test]
fn a_parent_constructor_result_becomes_the_derived_this() {
    let sites = site_texts(
        "(function () { class A { constructor() { return Array.prototype; } } class B extends A { constructor() { super(); this.push = 1; } } new B(); })();",
    );
    assert_eq!(sites, ["this.push"]);
}

#[test]
fn a_primitive_receiver_reads_the_string_prototype() {
    let out = dump("var c = ''.constructor; c.prototype.x = 1;", None);
    assert!(out.contains("builtin StringCtor"), "{out}");
    let sites = site_texts("var c = ''.constructor; c.prototype.x = 1;");
    assert_eq!(sites, ["c.prototype.x"]);
}

#[test]
fn sloppy_this_and_function_this_reach_the_global_object() {
    let sites = site_texts(
        "var g = Function('return this')(); g.String = 1; (function () { this.Array = 2; })();",
    );
    assert_eq!(sites, ["g.String", "this.Array"]);
}

#[test]
fn concatenated_keys_resolve_to_names() {
    let out = dump("var P = Array.prototype; P['pu' + 'sh'] = 1;", None);
    assert!(out.contains("string \"push\""), "{out}");
}

#[test]
fn direct_eval_falls_back_for_the_whole_program() {
    with_program("eval(s); var o = {};", |program, scoping| {
        let sites = points_to_sites(program, scoping, &FxHashMap::default(), &[]);
        assert_eq!(sites.len(), 1);
    });
}

const SHUFFLED: &str = "
var P = Array.prototype, S = String.prototype;
function put(o, k, v) { o[k] = v; return o; }
var helpers = { put: put, list: [P, S] };
helpers.list.forEach(function (proto) { put(proto, 'x' + 'y', function () {}); });
var b = put.bind(null, {});
b('a', 1);
var m = new Map(); m.set('k', S);
var w = m.get('k'); w.trim = null;
class C { constructor() { this.v = [1]; } get g() { return this.v; } }
var c = new C(); c.g.push(P);
for (var key in helpers) { helpers[key]; }
";

#[test]
fn shuffled_constraint_order_gives_identical_sets_and_sites() {
    let first = dump(SHUFFLED, None);
    assert!(first.contains("site"), "{first}");
    for seed in [1, 7, 2026, 99_991] {
        assert_eq!(dump(SHUFFLED, Some(seed)), first, "seed {seed}");
    }
}

#[test]
fn a_spent_budget_leaves_the_judgement_to_the_alias_scan() {
    with_program(SHUFFLED, |program, scoping| {
        let decoded = FxHashMap::default();
        let mut generator = super::generate::Gen::new(program, scoping, &decoded, &[]);
        generator.run(program);
        generator.g.cap_for_tests(3);
        generator.g.solve(None);
        assert!(generator.g.exhausted());
        assert!(generator.sites().is_empty());
    });
}

#[test]
fn code_built_at_run_time_reaches_every_built_in() {
    let sites = site_texts("var g = Function('return this')(); var k = f(); g[k][k] = 1;");
    assert_eq!(sites, ["g[k][k]"]);
    with_program(
        "var g = Function('return this')(); var k = f(); g[k][k] = 1;",
        |program, scoping| {
            let sites = points_to_sites(program, scoping, &FxHashMap::default(), &[]);
            let used = crate::proof::UsedNames::default();
            assert!(crate::proof::alias_refusal(&sites, &used, program.source_text).is_some());
        },
    );
}

#[test]
fn joining_arrays_of_arrays_settles_within_the_budget() {
    let source = "var a = [[1], [[2]]]; var s = '' + a; for (var i = 0; i < a.length; i++) { console.log(a[i] + s); }";
    let out = dump(source, None);
    assert!(!out.contains("exhausted"), "{out}");
}

#[test]
fn a_prototype_chain_that_loops_settles_within_the_budget() {
    let source = "function mk(p) { return Object.create(p); } var o = mk(mk({ a: 1 })); for (var k in o) { o[k]; } var c = Object.assign({}, o); Object.keys(o);";
    let out = dump(source, None);
    assert!(!out.contains("exhausted"), "{out}");
}

const SMALL_INPUTS: &[&str] = &[
    "var s = [new H()].join();",
    "var s = '' + [x];",
    "var a = Array.from(iterable);",
    "var m = new Map(iterable);",
    "var s = String.raw`${x}`;",
    "var it = { [Symbol.iterator]: function () { return [][Symbol.iterator](); } }; for (var v of it) { v; }",
    "var p = Object.getPrototypeOf([][Symbol.iterator]());",
];

const SMALL_INPUT_STEPS: u64 = 20_000;

#[test]
fn small_inputs_settle_in_few_steps() {
    for input in SMALL_INPUTS {
        let source = format!("function H() {{}} var x = new H(); var iterable = [[x, x]]; {input}");
        with_program(&source, |program, scoping| {
            let decoded = FxHashMap::default();
            let mut generator = super::generate::Gen::new(program, scoping, &decoded, &[]);
            generator.run(program);
            generator.g.solve(None);
            assert!(!generator.g.exhausted(), "{input}");
            let steps = generator.g.steps();
            assert!(steps < SMALL_INPUT_STEPS, "{input}: {steps} steps");
        });
    }
}

const SELF_REACHING_BOUND_CALLS: &[&str] = &[
    "document.defaultView.Object.defineProperty(String.prototype, m, { value: 1 });",
    "function d(c) { return String.fromCharCode(0x68) + c; } document.defaultView.Object.defineProperty(String.prototype, m, { value: 1 }); d(1);",
];

const HELD_OVERSHOOT: u64 = 64;

#[test]
fn a_bound_call_that_reaches_itself_ends_within_the_budget() {
    for input in SELF_REACHING_BOUND_CALLS {
        with_program(input, |program, scoping| {
            let decoded = FxHashMap::default();
            let mut generator = super::generate::Gen::new(program, scoping, &decoded, &[]);
            generator.run(program);
            generator.g.solve(None);
            let (held, cap) = generator.g.held_and_cap();
            assert!(
                held <= cap + HELD_OVERSHOOT,
                "{input}: held {held} of {cap}"
            );
            let sites = generator.sites();
            if generator.g.exhausted() {
                assert!(sites.is_empty(), "{input}");
            }
        });
    }
}

#[test]
fn a_spent_budget_stops_the_work_inside_one_handler() {
    let args = vec!["1"; 399].join(", ");
    let source = format!("var a = []; var p = a.push; p.call(a, {args});");
    with_program(&source, |program, scoping| {
        let decoded = FxHashMap::default();
        let mut generator = super::generate::Gen::new(program, scoping, &decoded, &[]);
        generator.run(program);
        generator.g.cap_elements_for_tests(300);
        generator.g.solve(None);
        assert!(generator.g.exhausted());
        let stores = generator.g.stores_issued();
        assert!(
            stores < 16,
            "{stores} stores issued after the budget ran out"
        );
    });
}

const ESCAPED_BEFORE_A_WORLD_SET: &[(&str, &[&str])] = &[
    (
        "var P = Object.create(Object); host(P); var q = host2(); if (c) { q = P; } q.defineProperty(String.prototype, 'x', { value: 1 });",
        &["q.defineProperty(String.prototype, 'x', { value: 1 })"],
    ),
    (
        "var o = {}; host(o); var q = host2(); if (c) { q = o; } Object.setPrototypeOf(q, Object); o.defineProperty(String.prototype, 'x', { value: 1 });",
        &[
            "Object.setPrototypeOf(q, Object)",
            "o.defineProperty(String.prototype, 'x', { value: 1 })",
        ],
    ),
    (
        "var o = {}; host(o); var q = host2(); if (c) { q = o; } q.__proto__ = Object; o.defineProperty(String.prototype, 'x', { value: 1 });",
        &[
            "q.__proto__",
            "o.defineProperty(String.prototype, 'x', { value: 1 })",
        ],
    ),
];

fn shuffled_site_texts(source: &str, shuffle: Option<u64>) -> Vec<String> {
    with_program(source, |program, scoping| {
        let decoded = FxHashMap::default();
        let mut generator = super::generate::Gen::new(program, scoping, &decoded, &[]);
        generator.run(program);
        generator.g.solve(shuffle);
        generator
            .sites()
            .iter()
            .map(|site| source[site.span().start as usize..site.span().end as usize].to_string())
            .collect()
    })
}

#[test]
fn an_object_that_escapes_before_it_reaches_a_world_set_keeps_its_prototype_definers() {
    for (source, site) in ESCAPED_BEFORE_A_WORLD_SET {
        for shuffle in [None, Some(1), Some(7), Some(2026), Some(99_991)] {
            let sites = shuffled_site_texts(source, shuffle);
            assert_eq!(sites, *site, "{source} {shuffle:?}");
        }
    }
}

#[test]
fn host_code_does_not_rewrite_a_root_binding_of_a_script() {
    let sites = site_texts("var list = [{}, {}]; var i = 0; list[i].x = 1; host(list[i]);");
    assert!(sites.is_empty(), "{sites:?}");
}

#[test]
fn a_timer_given_code_text_may_rewrite_a_root_binding() {
    let sites =
        site_texts("var list = [{}]; var i = 0; setTimeout('list = window', 0); list[i].x = 1;");
    assert_eq!(sites, ["list[i].x"]);
}

#[test]
fn a_timer_given_a_function_runs_no_code_text() {
    let sites =
        site_texts("var list = [{}]; var i = 0; setTimeout(function () {}, 0); list[i].x = 1;");
    assert!(sites.is_empty(), "{sites:?}");
}

#[test]
fn the_function_constructor_may_rewrite_a_root_binding() {
    let sites = site_texts("var list = [{}]; var i = 0; Function('list = this')(); list[i].x = 1;");
    assert_eq!(sites, ["list[i].x"]);
}

#[test]
fn code_text_from_a_global_runner_under_a_computed_key_may_rewrite_a_root_binding() {
    let sites = site_texts("var list = [{}]; var i = 0; window[k](text); list[i].x = 1;");
    assert_eq!(sites, ["list[i].x"]);
}

#[test]
fn code_text_may_rewrite_a_root_lexical_binding_of_a_script() {
    let sites = site_texts("let list = [{}]; setTimeout('list = window', 0); list[0].x = 1;");
    assert_eq!(sites, ["list[0].x"]);
}

#[test]
fn the_obfuscators_global_getter_text_rewrites_no_root_binding() {
    let sites = site_texts(
        "var list = [{}]; var i = 0; (function () { var g = Function('return (function() {}.constructor(\"return this\")( ));')(); g.x = 1; })(); list[i].y = 1;",
    );
    assert_eq!(sites, ["g.x"]);
}

#[test]
fn a_debugger_text_rewrites_no_root_binding() {
    let sites = site_texts(
        "var list = [{}]; var i = 0; (function () {}).constructor('debugger').call('action'); list[i].x = 1;",
    );
    assert!(sites.is_empty(), "{sites:?}");
}

#[test]
fn a_number_key_read_off_a_built_in_prototype_holds_only_what_the_program_stored() {
    let sites = site_texts("var p = Array.prototype; var i = 0; p[i].x = 1;");
    assert!(sites.is_empty(), "{sites:?}");
    let sites = site_texts("var p = Array.prototype; p[0] = Object; var i = 0; p[i].x = 1;");
    assert_eq!(sites, ["p[0]", "p[i].x"]);
}

#[test]
fn a_closed_eval_is_judged_as_code_text_not_given_up() {
    let inert = "function load() { var t = typeof eval('1;'); } var o = {}; o.x = 1;";
    assert!(site_texts(inert).is_empty());
    let host = "function load() { return typeof eval('require;'); } load();";
    assert!(site_texts(host).is_empty());
    let writes = "var list = [{}]; var i = 0; function f() { eval('globalThis.list = globalThis'); } f(); list[i].x = 1;";
    assert_eq!(site_texts(writes), ["list[i].x"]);
    assert_eq!(site_texts("function f(a) { eval('a'); } f(1);").len(), 1);
}

#[test]
fn a_store_fanned_out_past_the_budget_stops_before_its_work() {
    let source = format!("var v = {{}};{}", "v = {}; v[w] = 1;".repeat(3_000));
    with_program(&source, |program, scoping| {
        let decoded = FxHashMap::default();
        let mut generator = super::generate::Gen::new(program, scoping, &decoded, &[]);
        generator.run(program);
        generator.g.cap_for_tests(100_000);
        generator.g.solve(None);
        assert!(generator.g.exhausted());
        let wired = generator.g.stores_wired();
        assert!(wired < 10_000, "{wired} stores wired");
    });
}

#[test]
fn a_root_var_read_before_its_initialiser_may_hold_a_host_value() {
    let sites =
        site_texts("var k = 'String', j = 'x', E = 1; var NS = NS || {}; NS.view[k][j] = E;");
    assert!(sites.contains(&"NS.view[k][j]".to_string()), "{sites:?}");
    let sites = site_texts("var k = 'String', j = 'x', E = 1; var NS = typeof NS != 'undefined' ? NS : {}; NS.view[k][j] = E;");
    assert!(sites.contains(&"NS.view[k][j]".to_string()), "{sites:?}");
}

#[test]
fn a_root_var_without_an_initialiser_may_hold_a_host_value() {
    let sites = site_texts(
        "var k = 'String', j = 'x', E = 1; var document; document.defaultView[k][j] = E;",
    );
    assert!(
        sites.contains(&"document.defaultView[k][j]".to_string()),
        "{sites:?}"
    );
    let sites = site_texts("var k = 'String', j = 'x', E = 1; var NS; NS.view[k][j] = E;");
    assert!(sites.contains(&"NS.view[k][j]".to_string()), "{sites:?}");
}

#[test]
fn a_root_var_read_in_a_hoisted_function_may_hold_a_host_value() {
    let sites = site_texts("var k = 'String', j = 'x', E = 1; f(); var o = { view: {} }; function f() { o.view[k][j] = E; }");
    assert!(sites.contains(&"o.view[k][j]".to_string()), "{sites:?}");
}

#[test]
fn a_root_var_initialised_before_every_read_stays_precise() {
    let sites = site_texts(
        "var k = 'String', j = 'x', E = 1; var o = { view: {} }; o.view[k][j] = E; var p; p = { view: {} }; p.view[k][j] = E; var q = function () { q.view[k][j] = E; }; q.view = {};",
    );
    assert!(sites.is_empty(), "{sites:?}");
}

#[test]
fn a_root_binding_another_given_script_names_may_hold_a_host_value() {
    let source = "var k = 'String', j = 'x', E = 1; var t = { view: {} }; t.view[k][j] = E; let u = { view: {} }; u.view[k][j] = E;";
    assert!(site_texts(source).is_empty());
    let shared = untwist_core::semantic::SharedGlobals {
        names: ["t", "u"].iter().map(|name| name.to_string()).collect(),
        ..Default::default()
    };
    let _guard = untwist_core::semantic::assume_shared_globals(Some(shared));
    let sites = site_texts(source);
    assert_eq!(sites, ["t.view[k][j]", "u.view[k][j]"]);
}

#[test]
fn the_value_of_an_indirect_eval_may_be_what_its_text_computes() {
    let sites = site_texts(
        "var k = 'String', j = 'x', E = 1; window.eval('({a: this})').a[k][j] = E; (0, eval)('({d: document})').d.defaultView[k][j] = E;",
    );
    assert_eq!(
        sites,
        [
            "window.eval('({a: this})').a[k][j]",
            "(0, eval)('({d: document})').d.defaultView[k][j]"
        ]
    );
}

#[test]
fn eval_text_with_a_hashbang_line_runs() {
    let sites = site_texts(
        "var list = [{}]; var i = 0; window.eval('#!x\\nlist = window'); list[i].x = 1;",
    );
    assert_eq!(sites, ["list[i].x"]);
}

#[test]
fn text_only_an_async_or_generator_body_parses_runs() {
    for text in ["list = window; await 0", "list = window; yield 0"] {
        let source = format!(
            "var list = [{{}}]; var i = 0; Object.getPrototypeOf(async function* () {{}}).constructor('{text}')(); list[i].x = 1;"
        );
        assert_eq!(site_texts(&source), ["list[i].x"], "{text}");
    }
}

#[test]
fn a_class_parent_swapped_after_the_declaration_is_the_super_constructor() {
    let sites = site_texts(
        "(function () { var k = 'String', j = 'x', E = 1; function A() { return document.defaultView; } class B {} class C extends B {} Object.setPrototypeOf(C, A); new C()[k][j] = E; })();",
    );
    assert!(sites.contains(&"new C()[k][j]".to_string()), "{sites:?}");
}

#[test]
fn a_root_var_read_through_the_global_object_may_hold_a_host_value() {
    for source in [
        "var k = 'String', j = 'x', E = 1; var NS = window.NS || {}; NS.view[k][j] = E;",
        "var k = 'String', j = 'x', E = 1; var NS = this.NS || {}; NS.view[k][j] = E;",
        "var k = 'String', j = 'x', E = 1; var NS = self.NS = self.NS || {}; NS.view[k][j] = E;",
        "var k = 'String', j = 'x', E = 1; var NS = window['N' + 'S'] || {}; NS.view[k][j] = E;",
        "var k = 'String', j = 'x', E = 1; var w = window.NS; var NS = {}; w.view[k][j] = E;",
        "var k = 'String', j = 'x', E = 1; function get() { return window.NS; } var NS = get() || {}; NS.view[k][j] = E;",
    ] {
        assert!(!site_texts(source).is_empty(), "{source}");
    }
    let sites = site_texts(
        "var k = 'String', j = 'x', E = 1; var document = window.document; document.defaultView[k][j] = E;",
    );
    assert!(
        sites.contains(&"document.defaultView[k][j]".to_string()),
        "{sites:?}"
    );
}

#[test]
fn a_root_var_of_a_commonjs_file_read_through_the_global_object_may_be_a_host_value() {
    let sites = site_texts(
        "var k = 'String', j = 'x', E = 1; var document = {}; window.document.defaultView[k][j] = E;",
    );
    assert!(
        sites.contains(&"window.document.defaultView[k][j]".to_string()),
        "{sites:?}"
    );
}

#[test]
fn a_root_name_declared_only_by_a_block_function_may_hold_a_host_value() {
    for source in [
        "var k = 'String', j = 'x', E = 1; if (typeof NS == 'undefined') { function NS() {} } NS.view[k][j] = E;",
        "var k = 'String', j = 'x', E = 1; NS.view[k][j] = E; if (0) function NS() {}",
        "var k = 'String', j = 'x', E = 1; if (0) { function NS() {} } var NS; NS.view[k][j] = E;",
        "var k = 'String', j = 'x', E = 1; if (0) { function document() {} } document.defaultView[k][j] = E;",
    ] {
        assert!(!site_texts(source).is_empty(), "{source}");
    }
}

#[test]
fn a_root_function_declared_in_the_script_body_replaces_the_host_value() {
    let sites = site_texts(
        "var k = 'String', j = 'x', E = 1; function NS() {} NS.view = {}; NS.view[k][j] = E;",
    );
    assert!(sites.is_empty(), "{sites:?}");
}
