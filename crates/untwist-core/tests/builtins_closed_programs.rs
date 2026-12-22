use oxc_allocator::Allocator;
use untwist_core::parse::parse_program;
use untwist_core::semantic::builtins::{scan, Builtins, Reliance};
use untwist_core::semantic::{build_scoping, has_module_syntax};

const ROOTS: &[&str] = &[
    "Error",
    "Function",
    "Object",
    "Promise",
    "Reflect",
    "RegExp",
    "String",
    "Symbol",
    "TypeError",
    "eval",
];

const GLOBAL_KEYS: &[&str] = &[
    "Error",
    "Function",
    "Object",
    "Promise",
    "Reflect",
    "RegExp",
    "String",
    "Symbol",
    "TypeError",
    "eval",
    "globalThis",
    "window",
    "self",
    "global",
    "top",
    "parent",
    "frames",
    "__proto__",
];

const EVERY_ROOT: Reliance = Reliance {
    roots: ROOTS,
    members: &[("globalThis", false, GLOBAL_KEYS)],
};

fn verdict(source: &str) -> Builtins {
    let alloc = Allocator::default();
    let parsed = parse_program(&alloc, source);
    assert!(parsed.diagnostics.is_empty(), "{source}");
    let sem = build_scoping(&parsed.program);
    let module = has_module_syntax(&parsed.program);
    scan(&parsed.program, &sem.scoping, module, false, &EVERY_ROOT).verdict
}

const CLASS: &str = "let A = (() => { 'use strict'; function A(n) { this.n = n; } \
     Object.defineProperty(A.prototype, 'me', { value: function () { return this; } }); \
     return A; })();";

const SUPER: &str = "let B = (() => { 'use strict'; function B() {} \
     Object.defineProperty(B.prototype, 'say', { value: function () { \
     return Reflect.get(Object.getPrototypeOf(B.prototype), 'say', this).call(this); } }); \
     return B; })();";

fn with(helper: &str, rest: &str) -> String {
    format!("{helper} {rest}")
}

fn all_with(helper: &str, rests: &[&str], expected: Builtins) {
    for rest in rests {
        let source = with(helper, rest);
        assert_eq!(verdict(&source), expected, "{source}");
    }
}

#[test]
fn a_strict_method_that_returns_this_is_intact_in_a_program_that_only_prints() {
    all_with(
        CLASS,
        &[
            "",
            "console.log(new A(1).me().n);",
            "globalThis.console.log(new A(1).me());",
            "globalThis['console']['log'](Reflect.construct(A, [1]).me().n);",
            "const c = 'console', l = 'log'; globalThis[c][l](new A(1).me().n);",
            "const e = new globalThis.TypeError('x'); console.error(e.message);",
        ],
        Builtins::Intact,
    );
}

#[test]
fn a_strict_method_that_returns_this_stays_aliased_where_the_global_object_may_be_its_receiver() {
    all_with(
        CLASS,
        &[
            "setTimeout(new A(1).me);",
            "globalThis.f = new A(1).me; globalThis.f();",
            "globalThis['f'] = new A(1).me;",
            "f = new A(1).me; globalThis.f();",
            "var f = new A(1).me; globalThis.f();",
            "function f() {} globalThis.f();",
            "Object.defineProperty(globalThis, 'f', { get: new A(1).me });",
            "const g = globalThis; g.f = new A(1).me;",
            "(function () { this.f = new A(1).me; this.f(); })();",
            "this.f = new A(1).me; this.f();",
            "class C { [this.f]() {} }",
            "class C { p = this; }",
            "({ m() { return super.f(); } }).m();",
            "document.onclick = new A(1).me;",
            "window.f = new A(1).me;",
            "host(new A(1).me);",
            "console.log = new A(1).me;",
            "globalThis.console.log = new A(1).me;",
            "console.time = 1;",
            "delete globalThis.f;",
            "for (globalThis.f of [new A(1).me]) {}",
            "[globalThis.f] = [new A(1).me];",
            "parseInt = new A(1).me; globalThis.parseInt();",
            "import('x');",
            "const { f } = globalThis;",
            "globalThis[f];",
        ],
        Builtins::Aliased,
    );
}

#[test]
fn a_reflected_read_of_an_ordinary_name_is_judged_like_the_member_it_reads() {
    all_with(SUPER, &["", "console.log(new B().n);"], Builtins::Intact);
    all_with(
        CLASS,
        &[
            "const p = Reflect.get(Object.getPrototypeOf(new A(1)), 'n'); console.log(p);",
            "const k = 'n', p = Reflect.get(new A(1), k); console.log(p);",
        ],
        Builtins::Intact,
    );
}

#[test]
fn a_reflected_read_that_may_hand_back_a_builtin_stays_aliased() {
    all_with(
        CLASS,
        &[
            "const p = Reflect.get(new A(1), 'constructor');",
            "const p = Reflect.get(new A(1), '__proto__');",
            "const p = Reflect.get(Object, 'prototype');",
            "const p = Reflect.get(globalThis, 'Object');",
            "const p = Reflect.get(Reflect, 'get');",
            "const f = (k) => Reflect.get(new A(1), k);",
            "const p = Reflect.get(...a);",
            "const p = Reflect.get(new A(1), 'n', Object.prototype);",
            "const p = Reflect.get(1 && Object.prototype, 'n');",
            "const p = Object.getPrototypeOf(new A(1));",
            "const p = Reflect.get(Object.getPrototypeOf(new A(1)), 'constructor');",
            "const p = Reflect.get(Object.getPrototypeOf(class extends Object {}), 'assign');",
            "const p = Reflect.get(Object.getPrototypeOf(class extends Object {}), 'prototype');",
            "const p = Reflect.get(Object.getPrototypeOf(globalThis), 'n');",
            "const p = Reflect.get(Object.getPrototypeOf(...a), 'n');",
            "const p = Reflect.get(Object.getPrototypeOf(document), 'defaultView', document);",
        ],
        Builtins::Aliased,
    );
}

#[test]
fn a_key_that_is_a_number_or_the_instance_check_symbol_is_plain() {
    all_with(
        CLASS,
        &[
            "let n = 1; n = n >>> 0; const j = (a, b) => (5 ^ n || b)[5 ^ n || globalThis.Symbol.hasInstance](a); console.log(j(1, A));",
            "let n = 1; n = n >>> 0; const j = (a, b) => b[n ? 5 ^ n : Symbol.hasInstance](a); console.log(j(1, A));",
        ],
        Builtins::Intact,
    );
    all_with(
        CLASS,
        &[
            "let n = 1; n = n >>> 0; const j = (a, b, c) => (5 ^ n || b)[5 ^ n || c](a); console.log(j(1, A, 'x'));",
            "let n = 1; n = n >>> 0; const j = (a, b) => b[5 ^ n || 'constructor'](a); console.log(j(1, A));",
        ],
        Builtins::Aliased,
    );
}

#[test]
fn a_window_name_written_on_an_instance_is_intact_only_in_a_closed_program() {
    let row =
        "const s = (o, v) => { o.name = v; return o; }; console.log(s(new A(1).me(), 'x').name);";
    all_with(CLASS, &[row], Builtins::Intact);
    let hosted = format!("{row} host(s);");
    all_with(CLASS, &[&hosted], Builtins::Aliased);
}

#[test]
fn a_primitive_read_off_a_branch_that_may_be_the_global_object_keeps_a_program_closed() {
    all_with(
        CLASS,
        &["let n = 1; n = (n ? globalThis : n ^ 11).NaN; console.log(new A(n).me().n);"],
        Builtins::Intact,
    );
    all_with(
        CLASS,
        &[
            "let n = 1; n = (n ? globalThis : n).f; console.log(new A(n).me().n);",
            "let n = 1; (n ? globalThis : n).NaN = new A(n).me;",
            "let n = 1; const g = n ? globalThis : n; g.f = new A(n).me; g.f();",
        ],
        Builtins::Aliased,
    );
}

#[test]
fn a_block_function_that_becomes_a_script_global_opens_a_program() {
    all_with(
        CLASS,
        &["{ function parseInt() {} } console.log(new A(1).me().n);"],
        Builtins::Aliased,
    );
}

#[test]
fn a_reflected_read_of_a_name_that_reaches_a_constructor_or_a_prototype_is_never_intact() {
    let rows = [
        "Reflect.get(() => {}, 'constructor')('return this')();",
        "const c = 'constructor'; Reflect.get(() => {}, c)('return this')();",
        "const c = Reflect.get(() => {}, 'constructor'); c('return this')();",
        "Reflect.get(Reflect.get(new A(1), 'me'), 'constructor')('return this')();",
        "Reflect.get(Object.getPrototypeOf(() => {}), 'constructor')('return this')();",
        "Reflect.get(new String(''), '__proto__').concat = f;",
        "const p = '__proto__'; Reflect.get(new String(''), p).concat = 5;",
        "Reflect.get(new A(1), '__proto__').me = 5;",
        "Reflect.get(Reflect.get(new String(''), '__proto__'), 'concat').call = 5;",
        "Reflect.get?.(() => {}, 'constructor')('return this')();",
        "(Reflect?.get(new String(''), '__proto__')).concat = 5;",
        "Reflect['get'](() => {}, 'constructor')('return this')();",
        "Reflect.get(() => {}, `constructor`)('return this')();",
        "Reflect.get(() => {}, 'con' + 'structor')('return this')();",
        "Reflect.get([], '__defineGetter__');",
        "Reflect.get([], '__lookupGetter__');",
    ];
    for row in rows {
        let source = with(CLASS, row);
        assert_ne!(verdict(&source), Builtins::Intact, "{source}");
    }
}

#[test]
fn a_function_that_becomes_a_script_global_without_braces_opens_a_program() {
    all_with(
        CLASS,
        &[
            "if (1) function isNaN() {} console.log(new A(1).me().n);",
            "if (0); else function isNaN() {} console.log(new A(1).me().n);",
            "switch (1) { case 1: function isNaN() {} } console.log(new A(1).me().n);",
            "switch (1) { default: function isNaN() {} } console.log(new A(1).me().n);",
            "l: function isNaN() {} console.log(new A(1).me().n);",
            "{ l: function isNaN() {} } console.log(new A(1).me().n);",
            "l: { function isNaN() {} } console.log(new A(1).me().n);",
            "try { function isNaN() {} } catch {} console.log(new A(1).me().n);",
            "for (;;) { function isNaN() {} break; } console.log(new A(1).me().n);",
            "{ if (1) function isNaN() {} } console.log(new A(1).me().n);",
        ],
        Builtins::Aliased,
    );
}

#[test]
fn a_member_of_the_global_object_or_the_console_that_runs_code_or_is_deleted_is_never_intact() {
    let rows = [
        "console.log.constructor('return this')();",
        "console['log']['constructor']('return this')();",
        "const c = 'constructor'; console.log[c]('return this')();",
        "globalThis.console.log.constructor('return this')();",
        "console.log.call.constructor('return this')();",
        "console.log.__proto__.call = 5;",
        "(console.log).constructor('return this')();",
        "console?.log.constructor('return this')();",
        "globalThis.Function('return this')();",
        "new globalThis.Function('return this')();",
        "globalThis?.Function('return this')();",
        "const k = 'Function'; globalThis[k]('return this')();",
        "Function('return this')();",
        "globalThis.isNaN.constructor('return this')();",
        "parseInt.constructor('return this')();",
        "delete globalThis?.String;",
        "delete globalThis?.['String'];",
        "delete globalThis?.f;",
        "delete console?.log;",
        "delete globalThis?.console;",
        "delete globalThis.console?.log;",
        "delete (globalThis?.String);",
        "globalThis.String = 5;",
    ];
    for row in rows {
        let source = with(CLASS, row);
        assert_ne!(verdict(&source), Builtins::Intact, "{source}");
    }
}

#[test]
fn the_test_of_a_key_that_is_plain_either_way_is_still_read() {
    let rows = [
        "const o = {}; o[(String = 5) ? 1 : 2];",
        "const o = {}; o[(String.fromCharCode = 5) ? 1 : 2] = 3;",
        "const o = {}; o[(delete String.fromCharCode) ? 1 : 2];",
        "const o = {}; o[(String = 5, 1) || 2];",
        "const o = {}; o[host(Object) ? 1 : 2];",
        "const o = {}; o[(String = 5) ? Symbol.hasInstance : 2](1);",
        "const o = {}; ({ [(String = 5) ? 1 : 2]: 1 });",
        "class K { [(String = 5) ? 1 : 2]() {} }",
        "const o = {}; delete o[(String = 5) ? 1 : 2];",
        "const o = {}; [o[(String = 5) ? 1 : 2]] = [1];",
        "const o = {}; const { [(String = 5) ? 1 : 2]: z } = o;",
        "const o = {}; o[(String = 5) ? 1 : 2]++;",
        "const o = {}; Reflect.get(o, (String = 5) ? 'a' : 'b');",
    ];
    for row in rows {
        let source = with(CLASS, row);
        assert_ne!(verdict(&source), Builtins::Intact, "{source}");
    }
}

#[test]
fn a_side_effect_beside_a_reflected_or_primitive_read_is_still_read() {
    let rows = [
        "(String = 5, Reflect).get(new A(1), 'n');",
        "(String.fromCharCode = 5, Reflect).get(new A(1), 'n');",
        "globalThis[(String = 5, 'Reflect')].get(new A(1), 'n');",
        "Reflect[(String = 5, 'get')](new A(1), 'n');",
        "((String = 5) ? Reflect : Reflect).get(new A(1), 'n');",
        "Reflect.get((String = 5, Object).getPrototypeOf(new A(1)), 'n');",
        "Reflect.get(Object[(String = 5, 'getPrototypeOf')](new A(1)), 'n');",
        "Reflect.get(Object.getPrototypeOf((String = 5, new A(1))), 'n');",
        "Reflect.get((String = 5, new A(1)), 'n');",
        "Reflect.get(new A(1), (String = 5, 'n'));",
        "Reflect.get(new A(1), 'n', String = 5);",
        "Reflect.get(new A(1), 'n', new A(1), String = 5);",
        "let n = 1; (n ? globalThis : (String = 5)).NaN;",
        "let n = 1; ((String = 5) ? globalThis : n).NaN;",
        "let n = 1; (n ? (String = 5, globalThis) : n).NaN;",
        "let n = 1; (n ? globalThis[(String = 5, 'globalThis')] : n).NaN;",
        "let n = 1; (n ? globalThis : n)[(String = 5, 'NaN')];",
        "globalThis[(String = 5, 'NaN')];",
        "(String = 5, globalThis).NaN;",
        "console[(String = 5, 'log')](1);",
        "globalThis[(String = 5, 'console')].log(1);",
        "(String = 5, console).log(1);",
    ];
    for row in rows {
        let source = with(CLASS, row);
        assert_ne!(verdict(&source), Builtins::Intact, "{source}");
    }
}
