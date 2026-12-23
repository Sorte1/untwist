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
    let sem = build_scoping(&parsed.program);
    let module = has_module_syntax(&parsed.program);
    scan(&parsed.program, &sem.scoping, module, false, &EVERY_ROOT).verdict
}

fn assert_all(sources: &[&str], expected: Builtins) {
    for source in sources {
        assert_eq!(verdict(source), expected, "{source}");
    }
}

#[test]
fn a_builtin_called_through_the_global_object_is_intact_like_its_name() {
    assert_all(
        &[
            "const F = (p, f) => RegExp(p, f);",
            "const F = (p, f) => globalThis.RegExp(p, f);",
            "const F = (p, f) => new globalThis.RegExp(p, f);",
            "const F = (p, f) => (k ^ 5 || globalThis.RegExp)(p, f);",
            "const F = (m) => new globalThis.TypeError(m);",
            "const F = (m) => new globalThis['Error'](m);",
            "var r = globalThis.Object(p); r.x = 1;",
        ],
        Builtins::Intact,
    );
}

#[test]
fn a_write_through_a_global_builtin_member_is_still_seen() {
    assert_all(
        &[
            "globalThis.RegExp.foo = 1;",
            "globalThis.RegExp.prototype.exec = f;",
            "globalThis.Object.prototype.x = 1;",
            "globalThis.Symbol.hasInstance = f;",
        ],
        Builtins::Written,
    );
    assert_all(
        &[
            "globalThis['RegExp'].prototype.exec = f;",
            "(c ? globalThis.RegExp : x).prototype.exec = f;",
            "globalThis.RegExp(p).__proto__.exec = f;",
            "var p = globalThis.Promise; p.prototype.then = f;",
            "globalThis.Function('x')();",
            "globalThis.eval('x');",
            "globalThis.Object.getPrototypeOf(x).y = 1;",
            "globalThis.Reflect.get(o, k).y = 1;",
        ],
        Builtins::Aliased,
    );
    for source in [
        "globalThis.Object.defineProperty(String.prototype, 'split', d);",
        "globalThis.Object.assign(globalThis.RegExp, p);",
        "globalThis.Reflect.set(globalThis, 'RegExp', f);",
        "globalThis.Object.setPrototypeOf(o, globalThis.Object.prototype);",
    ] {
        assert_ne!(verdict(source), Builtins::Intact, "{source}");
    }
}

#[test]
fn an_instance_check_through_symbol_has_instance_is_intact() {
    assert_all(
        &[
            "const F = (a, b) => b[Symbol.hasInstance](a);",
            "const F = (a, b) => b[globalThis.Symbol.hasInstance](a);",
        ],
        Builtins::Intact,
    );
    assert_all(
        &["Function.prototype[Symbol.hasInstance].x = 1;"],
        Builtins::Written,
    );
    assert_all(
        &[
            "const F = (a, b) => b[Symbol.iterator](a);",
            "const F = (a, b) => b[Symbol.species](a);",
        ],
        Builtins::Aliased,
    );
}

#[test]
fn a_primitive_read_off_a_branch_that_may_be_the_global_object_is_intact() {
    assert_all(
        &[
            "var x = (c ? globalThis : t).undefined;",
            "var x = (c ? (d ? globalThis : u) : t).NaN;",
            "var x = (c || globalThis).Infinity;",
            "var x = (f(), globalThis).Infinity;",
            "(c ? globalThis : t).undefined = 1;",
        ],
        Builtins::Intact,
    );
    assert_all(
        &[
            "var x = (c ? globalThis : t).RegExp;",
            "(c ? globalThis : t)[k] = 1;",
            "(c ? globalThis : t).RegExp = 1;",
            "var x = (c ? RegExp : t).undefined;",
            "var x = (c ? globalThis : g = globalThis).undefined;",
        ],
        Builtins::Aliased,
    );
}

#[test]
fn a_constant_key_reads_the_global_object_like_its_text() {
    assert_all(
        &[
            "const X = 'console', N = 'log'; globalThis[X][N]('hi');",
            "const K = 'RegExp'; const F = (p) => globalThis[K](p);",
        ],
        Builtins::Intact,
    );
    assert_all(
        &[
            "const K = 'Function'; globalThis[K]('x')();",
            "const K = 'constructor'; o[K][K]('x')();",
        ],
        Builtins::Aliased,
    );
}

#[test]
fn a_binding_that_only_ever_holds_a_fresh_symbol_is_a_plain_key() {
    assert_all(
        &[
            "{ let tag; tag = Symbol('t'); f(o[tag]); }",
            "{ let tag = Symbol(); f(o[tag]); }",
            "{ const tag = (0, globalThis.Symbol)('t'); f(o[tag]); }",
            "{ const S = 'Symbol'; let tag; tag = (k ^ 1, globalThis[S])('t'); f(o[tag]); }",
            "let tag; tag = globalThis['Symbol']('t'); f(o[tag]);",
        ],
        Builtins::Intact,
    );
    assert_all(
        &[
            "{ let tag = Symbol('t'); tag = k; f(o[tag]); }",
            "{ let tag = Symbol('t'); tag += 'x'; f(o[tag]); }",
            "{ let tag = Symbol('t'); [tag] = k; f(o[tag]); }",
            "function g(tag) { tag = Symbol(); return o[tag]; }",
            "{ for (let tag of xs) { f(o[tag]); } }",
            "{ for (var tag in xs) { tag = Symbol(); f(o[tag]); } }",
            "var tag = Symbol('t'); f(o[tag]);",
            "{ let tag = Symbol(k); f(o[tag]); }",
            "{ let tag = Symbo('t'); f(o[tag]); }",
        ],
        Builtins::Aliased,
    );
}

#[test]
fn a_block_function_that_shares_the_name_of_a_symbol_key_spoils_it() {
    let inside =
        |body: &str| format!("(function () {{ var tag; tag = Symbol(); {body} f(o[tag]); }})();");
    for body in [
        "{ function tag() {} }",
        "if (k) function tag() {}",
        "if (k) {} else function tag() {}",
        "switch (k) { case 1: function tag() {} }",
        "try { function tag() {} } catch {}",
        "try {} catch { function tag() {} }",
        "for (;k;) { function tag() {} }",
        "{ { function tag() {} } }",
        "l: { function tag() {} }",
    ] {
        assert_eq!(verdict(&inside(body)), Builtins::Aliased, "{body}");
    }
    for body in [
        "{ function other() {} }",
        "(function () { { function tag() {} } })();",
        "{ let tag; { function tag2() {} } }",
    ] {
        assert_eq!(verdict(&inside(body)), Builtins::Intact, "{body}");
    }
    for source in [
        "if (k) function Symbol() {} f(o[Symbol.hasInstance]);",
        "switch (k) { case 1: function Symbol() {} } f(o[Symbol.hasInstance]);",
        "{ function Symbol() {} } { let tag = Symbol(); f(o[tag]); }",
    ] {
        assert_eq!(verdict(source), Builtins::Aliased, "{source}");
    }
}

#[test]
fn a_builtin_changed_through_a_key_of_the_global_object_is_never_intact() {
    let sources = [
        "const k = 'Object'; globalThis[k].keys = f;",
        "const k = 'Object'; delete globalThis[k].keys;",
        "const k = 'Object'; globalThis[k].keys += f;",
        "const k = 'Object'; globalThis[k].keys ??= f;",
        "const k = 'Object'; --globalThis[k].keys;",
        "const k = 'Object'; [globalThis[k].keys] = [f];",
        "const k = 'Object'; ({ a: globalThis[k].keys } = { a: f });",
        "const k = 'Object'; ({ ...globalThis[k].keys } = f);",
        "const k = 'Object'; for (globalThis[k].keys of [f]);",
        "const k = 'Object'; for (globalThis[k].keys in f);",
        "const k = 'Object'; Object.defineProperty(globalThis[k], 'keys', { value: f });",
        "const k = 'Object'; Object.defineProperties(globalThis[k], { keys: { value: f } });",
        "const k = 'Object'; Object.assign(globalThis[k], { keys: f });",
        "const k = 'Object'; Object.setPrototypeOf(globalThis[k], f);",
        "const k = 'Object'; Reflect.defineProperty(globalThis[k], 'keys', { value: f });",
        "const k = 'Object'; Reflect.deleteProperty(globalThis[k], 'keys');",
        "const k = 'Object'; globalThis[k] = f;",
        "const k = 'Object'; delete globalThis[k];",
        "const k = 'Object'; [globalThis[k]] = [f];",
        "const k = 'Object'; Object.defineProperty(globalThis, k, { value: f });",
        "const k = 'Object'; Object.assign(globalThis, { [k]: f });",
        "const k = 'Object'; Reflect.set(globalThis, k, f);",
        "const k = 'Object'; globalThis[k].prototype.x = f;",
        "const k = 'Object'; const p = 'prototype'; globalThis[k][p].x = f;",
        "const p = 'prototype'; Object[p].toString = f;",
        "const p = 'prototype'; const o = Object[p]; o.toString = f;",
        "const k = 'Object'; globalThis[k].keys++;",
        "const k = 'Object'; const o = globalThis[k]; o.keys = f;",
        "const k = 'Object'; f(globalThis[k]);",
        "const k = 'Object'; Reflect.set(globalThis[k], 'keys', f);",
        "const k = 'Map'; const m = globalThis[k]; m.groupBy = f;",
        "const k = 'process'; const p = globalThis[k]; f(p);",
        "const k = 'eval'; globalThis[k]('Object = 1');",
        "const k = 'window'; const w = globalThis[k]; w.Object = f;",
        "const k = 'defineProperty'; const w = frames[0].parent; Object[k](w, 'Object', {});",
        "const k = 'Object'; const g = typeof globalThis !== 'undefined' ? globalThis : {}; \
         g[k].keys = f;",
        "delete globalThis['Object'].keys;",
        "delete globalThis['Object'].prototype.toString;",
        "globalThis['Object'].keys = f;",
        "globalThis['Object'].keys++;",
        "[globalThis['Object'].keys] = [f];",
        "const o = globalThis['Object']; o.keys = f;",
        "globalThis[`Object`].keys = f;",
        "delete globalThis[`Object`].keys;",
    ];
    for source in sources {
        assert_ne!(verdict(source), Builtins::Intact, "{source}");
    }
}

#[test]
fn a_binding_the_engine_fills_without_a_visible_write_is_never_a_plain_key() {
    let sources = [
        "function hole(v) { var arguments; return v[arguments]; } hole([]).isArray = Symbol;",
        "function hole(v, k) { var k; return v[k]; } hole([], 'constructor').isArray = Symbol;",
        "function hole(v, k = 'constructor') { var k; return v[k]; } hole([]).isArray = Symbol;",
        "function hole(v, k) { k = Symbol('a'); return v[k]; } hole([]).isArray = Symbol;",
        "function hole(v, k) { var k = Symbol('a'); arguments[1] = 'constructor'; return v[k]; } \
         hole([], 1).isArray = f;",
        "function hole(v) { var k; { function k() {} } return v[k]; } hole([]).isArray = Symbol;",
        "function hole(v) { var k; for (k in v) ; return v[k]; } hole([]).isArray = Symbol;",
        "function hole(v) { let k; [k] = v; return v[k]; } hole([]).isArray = Symbol;",
        "function hole(v) { let k; k ??= v; return v[k]; } hole([]).isArray = Symbol;",
        "const hole = function k(v) { return v[k]; }; hole([]).isArray = Symbol;",
        "const hole = (v) => { try { v(); } catch (k) { return v[k]; } }; hole([]).isArray = Symbol;",
    ];
    for source in sources {
        assert_ne!(verdict(source), Builtins::Intact, "{source}");
    }
}
