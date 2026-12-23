use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{self, node_or_skip, Mode};

const REGEXP: &str = "const F = ((rc) => ((p, f) => (k ^ 0 || rc)(p, f)))(globalThis.RegExp);";

const CLASS: &str = "const A = (() => { \"use strict\"; function A(n) { this.n = n; } \
     Object.defineProperty(A.prototype, \"me\", { value: function () { return this; } }); \
     return A; })();";

const SUPER: &str = "const B = (() => { \"use strict\"; function B() { this.n = 2; } \
     Object.setPrototypeOf(B.prototype, A.prototype); \
     Object.defineProperty(B.prototype, \"me\", { value: function () { \
     return Reflect.get(Object.getPrototypeOf(B.prototype), \"me\", this).call(this).n; } }); \
     return B; })();";

const SAY: &str = "const say = (g) => { try { console.log(g()); } catch (e) { \
     console.log(e.message); } };";

const CHAIN: &str = "[...((p, q) => (p = (ug(), VALUE), q = (ug(), p)))()]";

fn lane(source: &str, unsafe_transforms: bool) -> String {
    Pipeline::new(Options {
        unsafe_transforms,
        ..Options::default()
    })
    .run(source)
    .code()
    .to_string()
}

fn default_lane(source: &str) -> String {
    lane(source, false)
}

fn unsafe_lane(source: &str) -> String {
    lane(source, true)
}

fn node_equal(label: &str, source: &str, runs: &[Mode<'_>]) {
    let Some(node) = node_or_skip() else {
        return;
    };
    let rows = [(label.to_string(), source.to_string())];
    let wrong = node_rows::mismatches(&node, &rows, runs);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

fn both_lanes(label: &str, source: &str) {
    node_equal(
        label,
        source,
        &[("default", &default_lane), ("unsafe", &unsafe_lane)],
    );
}

fn default_only(label: &str, source: &str) {
    node_equal(label, source, &[("default", &default_lane)]);
}

fn opaque(body: &str) -> String {
    format!("let out; (() => {{ var k = +globalThis.NaN & 7; {REGEXP} {CLASS} {body} }})();")
}

fn counted(before: &str, value: &str, after: &str) -> String {
    let chain = CHAIN.replace("VALUE", value);
    format!(
        "var root; let lexical; (() => {{ var Fv = 0, ug = () => Fv = Fv + 1 | 0; \
         let local; {SAY} {before} say(() => {chain}.join(\"-\")); {after} }})();"
    )
}

fn collapses(label: &str, before: &str, value: &str) {
    let source = counted(before, value, "");
    let code = default_lane(&source);
    assert!(code.contains(&format!("...{value}")), "{label}: {code}");
    both_lanes(label, &source);
}

fn keeps(label: &str, before: &str, value: &str, after: &str) {
    let source = counted(before, value, after);
    let code = default_lane(&source);
    assert!(!code.contains(&format!("...{value}")), "{label}: {code}");
    default_only(label, &source);
}

#[test]
fn a_program_with_strict_classes_that_only_prints_folds_in_the_default_lane() {
    for (label, body) in [
        (
            "class.js",
            "console.log(F(\"a\").source, new A(1).me().n);".to_string(),
        ),
        (
            "super.js",
            format!("{SUPER} console.log(F(\"a\").source, new B().me());"),
        ),
        (
            "opaque-construct.js",
            "const N = (c, a) => (k ^ 0 || globalThis.Reflect.construct)(c, a); \
             console.log(F(\"a\").source, N(globalThis.Error, [\"m\"]).message);"
                .to_string(),
        ),
    ] {
        let source = opaque(&body);
        let code = default_lane(&source);
        assert!(!code.contains("k ^"), "{label}: {code}");
        both_lanes(label, &source);
    }
}

#[test]
fn a_strict_method_called_on_the_global_object_keeps_the_printed_read() {
    let source = opaque(
        "globalThis.f = new A(1).me; const g = globalThis.f(); g[\"Reg\" + \"Exp\"] = 5; \
         const H = (0, () => (k ^ 0 || globalThis.RegExp)(\"a\")); \
         try { H(); } catch (e) { console.log(e.message); }",
    );
    let code = default_lane(&source);
    assert!(code.contains("k ^"), "{code}");
    default_only("global-receiver.js", &source);
}

#[test]
fn a_spread_copy_chain_of_a_proven_iterable_collapses_in_the_default_lane() {
    let generator = "function* (n) { yield n; yield n + 1; }";
    collapses(
        "local-generator.js",
        &format!("local = {generator};"),
        "local(3)",
    );
    collapses(
        "lexical-generator.js",
        &format!("lexical = {generator};"),
        "lexical(3)",
    );
    collapses(
        "root-generator.js",
        &format!("root = {generator};"),
        "root(3)",
    );
    collapses(
        "copied-generator.js",
        &format!("root = {generator}; globalThis.root = root;"),
        "root(3)",
    );
    collapses("set.js", "lexical = new globalThis.Set([1, 2]);", "lexical");
    collapses(
        "keyed-set.js",
        "const R = \"Set\"; lexical = new globalThis[R]([1, 2]);",
        "lexical",
    );
    collapses("const-set.js", "const s = new Set([1, 2]);", "s");
}

#[test]
fn a_spread_copy_chain_that_may_not_be_iterable_stays_in_the_default_lane() {
    let generator = "function* (n) { yield n; }";
    let made = format!("local = {generator};");
    keeps(
        "prototype.js",
        &format!("{made} local.prototype = {{}};"),
        "local(3)",
        "",
    );
    keeps(
        "keyed-prototype.js",
        &format!("const P = \"prototype\"; {made} local[P] = {{}};"),
        "local(3)",
        "",
    );
    keeps(
        "keyed-weak.js",
        "const R = \"WeakSet\"; local = new globalThis[R]([{}]);",
        "local",
        "",
    );
    keeps(
        "computed.js",
        "local = new Set([1]); local[Symbol.iterator] = 5;",
        "local",
        "",
    );
    keeps(
        "defined.js",
        "local = new Set([1]); Object.defineProperty(local, Symbol.iterator, { value: 5 });",
        "local",
        "",
    );
    keeps(
        "proto-iterator.js",
        "local = new Set([1]); delete Set.prototype[Symbol.iterator];",
        "local",
        "",
    );
    keeps(
        "twice.js",
        &format!("{made} local = () => 5;"),
        "local(3)",
        "",
    );
    keeps("later.js", "", "local(3)", &made);
    keeps(
        "branch.js",
        &format!("if (globalThis.go) {{ {made} }}"),
        "local(3)",
        "",
    );
    keeps(
        "plain.js",
        "local = function (n) { return n; };",
        "local(3)",
        "",
    );
    keeps(
        "async.js",
        "local = async function* (n) { yield n; };",
        "local(3)",
        "",
    );
    keeps(
        "global-name.js",
        &format!("root = {generator}; globalThis.root = () => 5;"),
        "root(3)",
        "",
    );
    keeps(
        "this-name.js",
        &format!("root = {generator}; (function () {{ this[\"ro\" + \"ot\"] = () => 5; }})();"),
        "root(3)",
        "",
    );
}

#[test]
fn a_binding_written_without_an_assignment_keeps_its_chain() {
    for (label, open, close) in [
        (
            "annex-b.js",
            "(function () { var h; h = new Set([1]); { function h() {} }",
            "})();",
        ),
        (
            "parameter.js",
            "(function (h) { var h; h = new Set([1]); arguments[0] = 5;",
            "})(2);",
        ),
        (
            "arguments.js",
            "(function () { var h = arguments; h = new Set([1]); arguments[0] = 5; h = 5;",
            "})(2);",
        ),
    ] {
        let chain = CHAIN.replace("VALUE", "h");
        let source = format!(
            "(() => {{ var Fv = 0, ug = () => Fv = Fv + 1 | 0; {SAY} {open} \
             say(() => {chain}.join(\"-\")); {close} }})();"
        );
        let code = default_lane(&source);
        assert!(!code.contains("...h"), "{label}: {code}");
        default_only(label, &source);
    }
}

#[test]
fn a_hoisted_function_that_may_run_before_the_assignment_keeps_its_chain() {
    let chain = CHAIN.replace("VALUE", "local");
    let source = format!(
        "(() => {{ var Fv = 0, ug = () => Fv = Fv + 1 | 0; let local; {SAY} \
         say(early); local = new Set([1]); say(early); \
         function early() {{ return {chain}.join(\"-\"); }} }})();"
    );
    let code = default_lane(&source);
    assert!(!code.contains("...local"), "{code}");
    default_only("hoisted.js", &source);
}

const GENERATOR: &str = "local = function* (n) { yield n; };";

const RETURNS_ITS_ARGUMENT: &str = "class R { constructor(o) { return o; } }";

#[test]
fn a_generator_whose_prototype_gets_another_next_keeps_its_chain() {
    for (index, write) in [
        "local.prototype.next = 5;",
        "const z = local.prototype; z.next = {};",
        "const z = local.prototype; z[\"next\"] = 5;",
        "const z = local.prototype; z[`next`] = 5;",
        "({ a: local.prototype.next } = { a: 5 });",
        "[local.prototype.next] = [5];",
        "for (local.prototype.next of [5]);",
        "local.prototype.next ||= 5; local.prototype.next &&= 5;",
        "Object.getPrototypeOf(local.prototype).next = 5;",
        "class F extends R { next = 5; } new F(local.prototype);",
        "class F extends R { 'next' = 5; } new F(local.prototype);",
        "class F extends R { [`next`] = 5; } new F(local.prototype);",
        "class F extends R { [\"ne\" + \"xt\"] = 5; } new F(local.prototype);",
        "class F extends R { [Symbol.iterator] = 5; } new F(local.prototype);",
    ]
    .iter()
    .enumerate()
    {
        let before = format!("{RETURNS_ITS_ARGUMENT} {GENERATOR} {write}");
        keeps(&format!("next-{index}.js"), &before, "local(3)", "");
    }
}

#[test]
fn an_iterable_whose_iterator_is_redefined_keeps_its_chain() {
    for (index, write) in [
        "class F extends R { [Symbol.iterator] = 5; } new F(local);",
        "const s = Symbol.iterator; class F extends R { [s] = 5; } new F(local);",
        "Object[`defineProperty`](local, Symbol.iterator, { value: 5 });",
        "Object[`defineProperties`](local, { [Symbol.iterator]: { value: 5 } });",
        "Object[`setPrototypeOf`](local, null);",
        "Object[`assign`](local, { [Symbol.iterator]: 5 });",
        "Object[\"define\" + \"Property\"](local, Symbol.iterator, { value: 5 });",
        "const d = `define${\"Property\"}`; Object[d](local, Symbol.iterator, { value: 5 });",
        "Reflect[`set`](local, Symbol.iterator, 5);",
        "Reflect[`defineProperty`](local, Symbol.iterator, { value: 5 });",
        "local[`__proto__`] = null;",
    ]
    .iter()
    .enumerate()
    {
        for made in ["new Set([1])", "[1]"] {
            let before = format!("{RETURNS_ITS_ARGUMENT} local = {made}; {write}");
            keeps(&format!("iterator-{index}.js"), &before, "local", "");
        }
    }
}

#[test]
fn a_class_with_ordinary_fields_leaves_a_spread_chain_collapsible() {
    collapses(
        "ordinary-fields.js",
        &format!("{GENERATOR} class P {{ size = 1; 'other' = 2; #own = 3; }} new P();"),
        "local(3)",
    );
}

#[test]
fn a_write_inside_a_loop_head_keeps_its_chain() {
    for (index, write) in [
        "for (const [z = Object.defineProperty(local, Symbol.iterator, { value: 5 })] of [[]]);",
        "for (const { z = Object[`setPrototypeOf`](local, null) } of [{}]);",
        "for (const [z = (local[Symbol.iterator] = 5)] of [[]]);",
        "for (const { z = delete Set.prototype[Symbol.iterator] } of [{}]);",
        "for (const [z = class { static x = Object.assign(local, { [Symbol.iterator]: 5 }); }] of [[]]);",
        "for (var { [Object.defineProperty(local, Symbol.iterator, { value: 5 })]: z } in { a: 1 });",
    ]
    .iter()
    .enumerate()
    {
        let before = format!("local = new Set([1]); {write}");
        keeps(&format!("head-{index}.js"), &before, "local", "");
    }
}

#[test]
fn a_spread_reached_without_running_the_assignment_keeps_its_chain() {
    let chain = CHAIN.replace("VALUE", "x");
    let show = format!("say(() => {chain}.join(\"-\"));");
    for (label, params, body) in [
        (
            "switch-later-case.js",
            "",
            format!("var x; switch (2) {{ case 1: x = [1, 2]; case 2: {show} }}"),
        ),
        (
            "switch-order.js",
            "",
            format!(
                "var x; for (const i of [2, 1]) switch (i) {{ \
                 case 2: {show} break; case 1: x = [1, 2]; }}"
            ),
        ),
        (
            "loop.js",
            "",
            format!("var x; for (let i = 0; i < 2; i++) {{ {show} x = [1, 2]; }}"),
        ),
        (
            "break.js",
            "",
            format!("var x; l: {{ if (Fv === 0) break l; x = [1, 2]; }} {show}"),
        ),
        (
            "finally.js",
            "",
            format!(
                "var x; try {{ try {{ null.a; x = [1, 2]; }} finally {{ {show} }} }} catch {{}}"
            ),
        ),
        (
            "closure.js",
            "",
            format!("var x; const g = () => {chain}.join(\"-\"); say(g); x = [1, 2]; say(g);"),
        ),
        (
            "method.js",
            "",
            format!(
                "var x; class Q {{ m() {{ return {chain}.join(\"-\"); }} }} \
                 say(() => new Q().m()); x = [1, 2];"
            ),
        ),
        (
            "generator.js",
            "",
            format!("var x; function* g() {{ yield 1; x = [1, 2]; }} g().next(); {show}"),
        ),
        (
            "arguments.js",
            "x",
            format!("var x; x = [1, 2]; arguments[0] = 5; {show}"),
        ),
        (
            "arguments-alias.js",
            "x",
            format!("var x; const a = arguments; x = [1, 2]; a[0] = 5; {show}"),
        ),
        (
            "arguments-arrow.js",
            "x",
            format!("var x; x = [1, 2]; (() => {{ arguments[0] = 5; }})(); {show}"),
        ),
        (
            "eval.js",
            "",
            format!("var x; x = [1, 2]; eval(\"x = 5\"); {show}"),
        ),
    ] {
        let source = format!(
            "(function ({params}) {{ var Fv = 0, ug = () => Fv = Fv + 1 | 0; {SAY} {body} }})(1);"
        );
        let code = default_lane(&source);
        assert!(!code.contains("...x"), "{label}: {code}");
        default_only(label, &source);
    }
}

#[test]
fn a_built_in_changed_in_a_quiet_program_keeps_the_printed_read() {
    for (index, row) in [
        "Reflect.get(() => {}, \"constructor\")(\"globalThis.RegExp = 5\")();",
        "const c = \"constructor\"; Reflect.get(() => {}, c)(\"globalThis.RegExp = 5\")();",
        "Reflect.get(Object.getPrototypeOf(() => {}), \"constructor\")(\"globalThis.RegExp = 5\")();",
        "(globalThis.RegExp = 5, Reflect).get(new A(1), \"n\");",
        "Reflect.get((globalThis.RegExp = 5, Object).getPrototypeOf(new A(1)), \"n\");",
        "console.log.constructor(\"globalThis.RegExp = 5\")();",
        "globalThis.Function(\"globalThis.RegExp = 5\")();",
        "delete globalThis?.RegExp;",
        "const o = {}; o[(globalThis.RegExp = 5) ? 1 : 2];",
        "const o = {}; o[(RegExp = 5, 1) || 2] = 3;",
    ]
    .iter()
    .enumerate()
    {
        let source = opaque(&format!(
            "{row} const H = (0, () => (k ^ 0 || globalThis.RegExp)(\"a\")); \
             try {{ H(); }} catch (e) {{ console.log(e.message); }}"
        ));
        let code = default_lane(&source);
        assert!(code.contains("k ^"), "{index}: {code}");
        default_only(&format!("quiet-{index}.js"), &source);
    }
}

#[test]
fn a_step_count_read_after_a_collapsed_spread_stays_right() {
    for (label, after) in [
        ("read-after.js", "console.log(ug());"),
        ("read-after-variable.js", "ug(); console.log(Fv);"),
        ("read-after-twice.js", "console.log(ug(), ug());"),
    ] {
        both_lanes(label, &counted("local = [1, 2];", "local", after));
    }
}
