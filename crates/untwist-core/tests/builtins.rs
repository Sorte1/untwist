use oxc_allocator::Allocator;
use untwist_core::parse::parse_program;
use untwist_core::semantic::builtins::{intact, scan, Builtins, Reliance};
use untwist_core::semantic::{build_scoping, has_module_syntax};

const MATH_ROUND: Reliance = Reliance {
    roots: &["Math"],
    members: &[("Math", false, &["round"])],
};

fn verdict(source: &str) -> Builtins {
    let alloc = Allocator::default();
    let parsed = parse_program(&alloc, source);
    let sem = build_scoping(&parsed.program);
    let module = has_module_syntax(&parsed.program);
    scan(&parsed.program, &sem.scoping, module, false, &MATH_ROUND).verdict
}

fn first_look_is_intact(source: &str) -> bool {
    let alloc = Allocator::default();
    let parsed = parse_program(&alloc, source);
    let sem = build_scoping(&parsed.program);
    let module = has_module_syntax(&parsed.program);
    intact(&parsed.program, &sem.scoping, module, &MATH_ROUND)
}

#[test]
fn a_program_that_only_calls_the_member_is_intact() {
    assert_eq!(
        verdict("x = Math.round(1.5) + Math.floor(2.5);"),
        Builtins::Intact
    );
    assert!(first_look_is_intact("x = Math.round(1.5);"));
}

#[test]
fn a_write_to_a_member_nobody_relies_on_is_not_intact() {
    assert_eq!(verdict("Math.floor = function () {};"), Builtins::Aliased);
}

#[test]
fn a_write_to_a_relied_on_member_is_written() {
    for source in [
        "Math.round = function () {};",
        "Math['round'] = function () {};",
        "Math[key] = function () {};",
        "delete Math.round;",
        "Object.defineProperty(Math, 'round', {});",
        "Reflect.set(Math, 'round', f);",
        "Object.assign(Math, patch);",
        "Math = {};",
        "globalThis.Math = {};",
        "window.Math.round = f;",
        "this.Math = {};",
        "globalThis[name] = {};",
    ] {
        assert_eq!(verdict(source), Builtins::Written, "{source}");
    }
}

#[test]
fn a_root_used_as_a_value_is_aliased() {
    for source in [
        "var M = Math;",
        "f(Math);",
        "var g = globalThis;",
        "f(this);",
    ] {
        assert_eq!(verdict(source), Builtins::Aliased, "{source}");
        assert!(!first_look_is_intact(source), "{source}");
    }
}

#[test]
fn a_root_outside_the_reliance_is_still_a_root() {
    assert_eq!(
        verdict("var O = Object; JSON.parse = f;"),
        Builtins::Aliased
    );
    assert_eq!(verdict("JSON.parse = f;"), Builtins::Aliased);
}

#[test]
fn a_local_binding_of_the_same_name_is_not_the_built_in() {
    assert_eq!(
        verdict("function f(Math) { Math.round = 1; return Math; }"),
        Builtins::Intact
    );
}

const ARRAY_CONCAT: Reliance = Reliance {
    roots: &["Array"],
    members: &[
        ("Array", false, &["prototype"]),
        ("Array", true, &["concat"]),
    ],
};

const JSON_PARSE: Reliance = Reliance {
    roots: &["JSON"],
    members: &[("JSON", false, &["parse"])],
};

fn verdict_for(source: &str, reliance: &Reliance) -> Builtins {
    let alloc = Allocator::default();
    let parsed = parse_program(&alloc, source);
    let sem = build_scoping(&parsed.program);
    let module = has_module_syntax(&parsed.program);
    scan(&parsed.program, &sem.scoping, module, false, reliance).verdict
}

#[test]
fn a_prototype_reached_through_a_value_and_written_is_not_intact() {
    for source in [
        "[].__proto__.concat = f;",
        "[]['__proto__'].concat = f;",
        "[][`__proto__`].concat = f;",
        "[].constructor.prototype.concat = f;",
        "[].constructor['prototype'].concat = f;",
        "Object.getPrototypeOf([]).concat = f;",
        "Reflect.getPrototypeOf([]).concat = f;",
        "Reflect.get([], '__proto__').concat = f;",
        "Object.getPrototypeOf.call(null, []).concat = f;",
        "[].__proto__['concat'] = f;",
        "[].__proto__[key] = f;",
        "delete [].__proto__.concat;",
        "[].__proto__.concat += f;",
        "[].__proto__.concat.call = f;",
        "Object.defineProperty([].__proto__, 'concat', { value: f });",
        "Object.assign(Object.getPrototypeOf([]), { concat: f });",
        "Object.setPrototypeOf([].__proto__, p);",
        "[].__proto__.__defineGetter__('concat', f);",
        "function g(a) { a.__proto__.concat = f; }",
        "if (!Array.prototype.concat) { Array.prototype.concat = 1; } [].__proto__['concat'] = f;",
        "x.Array = f;",
    ] {
        assert_eq!(
            verdict_for(source, &ARRAY_CONCAT),
            Builtins::Aliased,
            "{source}"
        );
    }
}

#[test]
fn a_prototype_reached_through_a_value_that_escapes_is_aliased() {
    for source in [
        "(function (A) { A.prototype.concat = f; })([].constructor);",
        "var p = [].__proto__;",
        "var p = x.__proto__ || y;",
        "var g = Object.getPrototypeOf;",
        "var g = Object.getPrototypeOf.bind();",
        "var p = x?.__proto__;",
        "function g() { return x.constructor; }",
        "var o = { p: [].constructor.prototype };",
        "var c = x.__lookupGetter__('__proto__').call([]);",
        "var c = x.constructor('return this')();",
        "var c = new x.constructor('return this');",
        "Function('return this')();",
        "new Function('Array.prototype.concat = f')();",
        "(0, eval)('Array.prototype.concat = f');",
        "eval('Array.prototype.concat = f');",
        "setTimeout('Array.prototype.concat = f');",
        "window.setTimeout(code, 0);",
        "require('vm').runInThisContext('Array.prototype.concat = f');",
        "var A = top.Array;",
        "(0, x.constructor)('return this');",
        "(a || Function)('return this');",
    ] {
        assert_eq!(
            verdict_for(source, &ARRAY_CONCAT),
            Builtins::Aliased,
            "{source}"
        );
    }
}

#[test]
fn reading_through_a_reached_prototype_without_letting_it_go_is_intact() {
    for source in [
        "if (x.constructor === Array) {}",
        "y = x.constructor.name;",
        "y = typeof x.constructor;",
        "y = x.constructor && x.constructor.name;",
        "y = Object.prototype.hasOwnProperty.call(o, k);",
        "y = x.__proto__.toString.call(o);",
        "y = o instanceof x.constructor;",
        "setTimeout(function () {}, 1); setTimeout(() => 1); (function () { function tick() {} setInterval(tick, 5); })();",
        "x.constructor.count = 1;",
        "\"Object\" === t && r.constructor && (t = r.constructor.name);",
        "y = (0, x.constructor, 1);",
        "if (\"Object\" === t && r.constructor) t = r.constructor.name;",
        "while (!x.constructor) {}",
        "y = x.__proto__ ? 1 : 2;",
    ] {
        assert_eq!(verdict_for(source, &JSON_PARSE), Builtins::Intact, "{source}");
    }
    for source in [
        "if (x.constructor === Array) {}",
        "y = x.constructor.name;",
        "y = x.__proto__.toString.call(o);",
    ] {
        assert_eq!(
            verdict_for(source, &ARRAY_CONCAT),
            Builtins::Intact,
            "{source}"
        );
    }
}

#[test]
fn json_reached_through_a_value_and_written_is_not_intact() {
    for source in [
        "(function () { return this; })().JSON.parse = f;",
        "Function('return this')().JSON.parse = f;",
        "document.defaultView.JSON.parse = f;",
        "top.JSON.parse = f;",
        "globalThis[k].parse = f;",
        "x.constructor.constructor('return this')().JSON = { parse: f };",
    ] {
        assert_ne!(
            verdict_for(source, &JSON_PARSE),
            Builtins::Intact,
            "{source}"
        );
    }
}

#[test]
fn a_prototype_read_through_a_pattern_or_a_spelled_key_is_aliased() {
    for source in [
        "var { __proto__: p } = []; p.round = 1;",
        "var { constructor: c } = [];",
        "var { __proto__ } = [];",
        "({ __proto__: p } = []);",
        "({ __proto__ } = []);",
        "function f({ __proto__: p }) { return p; }",
        "var k = '__proto__'; var { [k]: p } = [];",
        "var p = []['__pro' + 'to__'];",
        "var p = []['__pro' + `to__`];",
        "var p = [][`__${k}__`];",
        "var k = '__pro'; k += 'to__'; var p = [][k];",
        "var k = '__proto__'; x = [][k];",
        "var a = '__pro', b = 'to__'; x = [][a + b];",
        "var a = '__pro', b = 'to__', k = a + b; x = [][k];",
        "var o = { k: '__proto__' }; x = [][o.k];",
        "function g(o, k) { return o[k]; } x = g([], '__proto__');",
        "function g(o, k) { return o[k]; } x = g([], `constructor`);",
        "var parts = 'a constructor'.split(' '); x = (function () {})[parts[1]];",
        "var [k] = ['__proto__']; x = [][k];",
        "var k = 'a'; k = 'con' + 'structor'; x = (function () {})[k];",
        "var k; ({ k = '__proto__' } = {}); x = [][k];",
        "for (var k of ['__proto__']) { x = [][k]; }",
        "var j = '__proto__', k = j; x = [][k];",
        "x = [][atob('X19wcm90b19f')];",
        "x = [][String.fromCharCode(95, 95, 112, 114, 111, 116, 111, 95, 95)];",
    ] {
        assert_eq!(verdict(source), Builtins::Aliased, "{source}");
    }
}

#[test]
fn a_key_that_cannot_spell_a_prototype_name_stays_intact() {
    for source in [
        "var a = [1, 2], n = 0; n += 1; x = a[n * 2] + a[n - 1] + a[-n];",
        "var o = { ab: 1 }; x = o['a' + 'b'];",
        "x = o[0] + o['x'] + o[`y`] + o['a' + 1];",
        "const k = 'dyn'; x = o[k];",
        "const k = 'dy' + 'n'; x = o[k];",
        "var { a: b } = o;",
        "({ a } = o);",
    ] {
        assert_eq!(verdict(source), Builtins::Intact, "{source}");
    }
}

#[test]
fn a_key_from_a_parameter_an_enumeration_or_an_opaque_call_aliases_the_built_ins() {
    for source in [
        "function f(k) { return [][k]; }",
        "for (var k in o) { x = o[k]; }",
        "x = cache[id()];",
        "for (var p in b) { d[p] = b[p]; }",
        "function f(o, k) { var v = o[k]; return v; }",
        "function f(b, c) { for (var p in b) { x = c[p]; } }",
        "function f(a, k) { for (var i = 0; i < a.length; i++) { x = a[i]; } i = k; }",
        "var k = 'dyn'; x = o[k];",
        "let k = 'dyn'; x = o[k];",
        "const k = '__pro' + 'to__'; x = [][k];",
        "const k = 'constructor'; x = (function () {})[k];",
        "x = r[Symbol.iterator];",
        "x = o[atob('Zm9v')];",
        "x = [][[]];",
        "x = o[typeof y];",
        "function f(b) { var d = {}; for (var p in b) { d[p] = b[p]; } return d; }",
        "var R = Reflect;",
        "var { getPrototypeOf } = Reflect;",
        "x = (0, Reflect).getPrototypeOf([]);",
        "function g() { return Reflect; }",
        "function f(b) { for (var p in b) { b = g(); x = b[p]; } }",
    ] {
        assert_eq!(verdict(source), Builtins::Aliased, "{source}");
        assert!(!first_look_is_intact(source), "{source}");
    }
}

#[test]
fn a_long_chain_of_computed_reads_is_scanned_in_linear_time() {
    let depth = 400;
    let chain = "[i]".repeat(depth);
    let source = format!("var a = [], i = g(); var v = a{chain}; x = a{chain}.y;");
    let started = std::time::Instant::now();
    assert_eq!(verdict(&source), Builtins::Aliased);
    let spent = started.elapsed();
    assert!(
        spent < std::time::Duration::from_secs(2),
        "{depth} levels took {spent:?}"
    );
}

#[test]
fn super_in_a_sloppy_method_may_hand_the_global_object_to_a_getter() {
    let source = "const o = { __proto__: { get x() { \"use strict\"; return this; } }, m() { return super.x; } };\nconst m = o.m;\nm();\nx = Math.round(1.5);\n";
    assert_eq!(verdict(source), Builtins::Aliased);
    let strict = "\"use strict\";\nconst o = { __proto__: { get x() { return this; } }, m() { return super.x; } };\nconst m = o.m;\nm();\nx = Math.round(1.5);\n";
    assert_eq!(verdict(strict), Builtins::Intact);
}

#[test]
fn a_built_in_outside_its_listed_harmless_shapes_is_not_intact() {
    for source in [
        "(0 || [].__proto__).toString = f;",
        "(1 ? [].__proto__ : 0).toString = f;",
        "(1 && Array).prototype.toString = f;",
        "(1 && Reflect).getPrototypeOf([]).toString = f;",
        "({}).constructor.getPrototypeOf([]).toString = f;",
        "globalThis.Object.getPrototypeOf([]).toString = f;",
        "with ([]) { constructor.prototype.toString = f; }",
        "var G = __lookupGetter__.call({}, '__proto__');",
        "constructor.getPrototypeOf([]).toString = f;",
        "if (!Array.prototype.toJSON) { Array.prototype.toJSON = f; }",
        "Object.prototype.toJSON ||= f;",
        "import('data:text/javascript,1');",
        "Function.call(null, 'x')();",
        "eval.call(null, 'x');",
        "var p = Array['prototype'];",
        "var p = Array?.prototype;",
        "var p = Array[`prototype`];",
        "Array.prototype.push(1);",
        "y = Object.getPrototypeOf(x) === Array.prototype;",
    ] {
        assert_ne!(
            verdict_for(source, &ARRAY_CONCAT),
            Builtins::Intact,
            "{source}"
        );
    }
}

#[test]
fn a_script_var_named_like_a_built_in_is_the_built_in() {
    assert_eq!(
        verdict_for("var Array; Array.prototype.concat = f;", &ARRAY_CONCAT),
        Builtins::Written
    );
    assert_eq!(
        verdict_for("var Reflect;", &ARRAY_CONCAT),
        Builtins::Aliased
    );
}

#[test]
fn listed_harmless_shapes_stay_intact() {
    for source in [
        "y = Object.keys(o).map(f);",
        "y = Array.isArray(a) && Array.from(a);",
        "y = Object.prototype.hasOwnProperty.call(o, k);",
        "y = Array.prototype.slice.call(arguments);",
        "y = Function.prototype.call.bind(Object.prototype.toString);",
        "y = typeof Symbol === 'function' && Symbol.iterator;",
        "y = new Map(); z = x instanceof Array;",
        "y = Math.max(1, 2) + Number.MAX_SAFE_INTEGER + JSON.stringify(o).length;",
        "window.addEventListener('x', f); y = window.location.href;",
        "y = String.fromCharCode(97) + String(x);",
    ] {
        assert_eq!(
            verdict_for(source, &ARRAY_CONCAT),
            Builtins::Intact,
            "{source}"
        );
    }
}

const ATOB: Reliance = Reliance {
    roots: &["atob"],
    members: &[],
};

#[test]
fn a_method_result_on_a_root_or_reached_receiver_is_reached() {
    for source in [
        "[].__proto__.valueOf().concat = f;",
        "[].__proto__.sort().concat = f;",
        "var p = [].__proto__.valueOf();",
        "var p = [].__proto__.reverse();",
        "[].constructor.valueOf().prototype.concat = f;",
        "({}).constructor.valueOf().getPrototypeOf([]).concat = f;",
        "(function () {}).constructor.valueOf()('Array.prototype.concat = f')();",
        "Object.assign([].__proto__.valueOf(), { concat: f });",
        "globalThis.valueOf().Reflect.getPrototypeOf([]).concat = f;",
        "var g = globalThis.valueOf();",
        "var g = this.valueOf();",
    ] {
        assert_ne!(
            verdict_for(source, &ARRAY_CONCAT),
            Builtins::Intact,
            "{source}"
        );
    }
}

#[test]
fn a_sloppy_this_reaches_every_built_in_root_and_code_runner() {
    for source in [
        "(function () { return this.Reflect.getPrototypeOf([]); })();",
        "(function () { return this.valueOf(); })();",
        "(function () { this.eval('atob = f'); })();",
        "(function () { this.Function('atob = f')(); })();",
        "(function () { var R = this.Reflect; })();",
    ] {
        assert_ne!(verdict_for(source, &ATOB), Builtins::Intact, "{source}");
    }
}

#[test]
fn a_code_runner_read_off_the_global_object_is_a_root() {
    for source in [
        "var e = globalThis.eval;",
        "var F = globalThis.Function;",
        "[globalThis.eval][0]('atob = f');",
        "var e = window['eval'];",
        "var e = this.eval;",
    ] {
        assert_ne!(verdict_for(source, &ATOB), Builtins::Intact, "{source}");
    }
}

#[test]
fn a_timer_is_a_code_runner_outside_a_direct_call_with_a_function() {
    for source in [
        "var t = setTimeout; t('atob = f', 0);",
        "setTimeout.call(null, 'atob = f', 0);",
        "setInterval.apply(null, ['atob = f', 0]);",
        "var t = setTimeout.bind(null, 'atob = f');",
        "var s = globalThis.setTimeout; s(function () {});",
        "setImmediate('atob = f');",
        "setTimeout(code, 0);",
        "function tick() {} setImmediate(tick);",
        "setTimeout(tick.bind(o));",
        "window.setInterval('atob = f', 1);",
        "(function () { this.setTimeout('atob = f'); })();",
        "var t = typeof setImmediate === 'function' ? setImmediate : setTimeout;",
    ] {
        assert_ne!(verdict_for(source, &ATOB), Builtins::Intact, "{source}");
    }
    for source in [
        "setTimeout(function () {}, 1);",
        "setInterval(() => 1, 5);",
        "(function () { function tick() {} setImmediate(tick); })();",
        "window.setTimeout(function () {}, 0);",
        "typeof setTimeout;",
    ] {
        assert_eq!(verdict_for(source, &ATOB), Builtins::Intact, "{source}");
    }
}

#[test]
fn a_listed_static_or_a_global_function_hands_out_a_fresh_value() {
    for source in [
        "var k = Object.keys(o);",
        "var a = Array.from(x);",
        "var r = window.fetch(u);",
        "var p = Promise.resolve(1);",
        "var n = this.foo();",
        "var s = (function () { return String(this.toString()); })();",
    ] {
        assert_eq!(verdict_for(source, &ATOB), Builtins::Intact, "{source}");
    }
}

const FOLDING: Reliance = Reliance {
    roots: &["eval", "String", "undefined", "Infinity", "NaN"],
    members: &[],
};

#[test]
fn a_primitive_global_used_as_a_value_aliases_nothing() {
    for source in [
        "f(undefined);",
        "var u = undefined;",
        "x = [Infinity, NaN, undefined].join();",
        "console.log([7, undefined].length);",
    ] {
        assert_eq!(verdict_for(source, &FOLDING), Builtins::Intact, "{source}");
    }
}

#[test]
fn a_built_in_beside_a_primitive_global_is_still_judged() {
    for source in ["var String = undefined; f(String);", "f(eval, undefined);"] {
        assert_ne!(verdict_for(source, &FOLDING), Builtins::Intact, "{source}");
    }
}

#[test]
fn a_binding_that_only_holds_a_fresh_symbol_is_a_harmless_key() {
    for source in [
        "const tag = Symbol('tag'); const o = { [tag]: 1 }; f(o[tag]);",
        "const tag = Symbol(); x = [][tag];",
        "let tag = Symbol('tag'); x = [][tag];",
        "const tag = Symbol(`t`); o[tag] = 1; x = o[tag];",
    ] {
        assert_eq!(verdict(source), Builtins::Intact, "{source}");
    }
}

#[test]
fn a_symbol_key_that_may_not_be_fresh_still_aliases() {
    for source in [
        "var tag = Symbol('tag'); x = [][tag];",
        "const tag = Symbol(name); x = [][tag];",
        "const tag = Symbol.for('tag'); x = [][tag];",
        "const tag = Symbol.iterator; x = [][tag];",
        "function f(Symbol) { const tag = Symbol('t'); return [][tag]; }",
    ] {
        assert_eq!(verdict(source), Builtins::Aliased, "{source}");
    }
}
