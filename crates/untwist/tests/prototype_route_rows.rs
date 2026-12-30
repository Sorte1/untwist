use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{mismatches, node_or_skip, script_mismatches, Mode};

const GETTER: &str = "{ configurable: true, get() { return this; } }";
const DIRECT: &str = "Object.defineProperty(P, 'own', GETTER);";

const ROUTES: [(&str, &str); 21] = [
    ("direct", "var P = Object.prototype;"),
    ("literal", "var P = ({}).__proto__;"),
    ("get-prototype-of", "var P = Object.getPrototypeOf({});"),
    ("reflect", "var P = Reflect.getPrototypeOf({});"),
    ("constructor", "var P = ({}).constructor.prototype;"),
    ("destructured-object", "var { prototype: P } = Object;"),
    ("destructured-literal", "var { __proto__: P } = {};"),
    ("renamed-object", "var O = Object; var P = O.prototype;"),
    ("built-key", "var P = Object[['proto', 'type'].join('')];"),
    ("global-key", "var P = globalThis['Obj' + 'ect'].prototype;"),
    (
        "callback",
        "var P; [Object.prototype].forEach(function (p) { P = p; });",
    ),
    ("array-chain", "var P = [].__proto__.__proto__;"),
    ("function-chain", "var P = (() => 0).__proto__.__proto__;"),
    (
        "class",
        "class K { m() { return super.constructor.prototype; } } var P = new K().m();",
    ),
    ("parsed", "var P = JSON.parse('{}').__proto__;"),
    ("indirect-eval", "var P = (0, eval)('Object.prototype');"),
    (
        "function-text",
        "var P = Function('return Object.prototype')();",
    ),
    ("holder", "var h = { p: Object.prototype }; var P = h.p;"),
    ("reflect-get", "var P = Reflect.get(Object, 'prototype');"),
    ("math", "var P = Math.__proto__;"),
    (
        "generator",
        "var P = (function* () { yield Object.prototype; })().next().value;",
    ),
];

const DEFINERS: [(&str, &str); 9] = [
    (
        "renamed",
        "const D = Object.defineProperty; D(P, 'own', GETTER);",
    ),
    (
        "destructured",
        "const { defineProperty: D } = Object; D(P, 'own', GETTER);",
    ),
    ("reflect", "Reflect.defineProperty(P, 'own', GETTER);"),
    ("several", "Object.defineProperties(P, { own: GETTER });"),
    (
        "old-name",
        "P.__defineGetter__('own', function () { return this; });",
    ),
    (
        "called",
        "Object.defineProperty.call(null, P, 'own', GETTER);",
    ),
    (
        "applied",
        "Reflect.apply(Object.defineProperty, null, [P, 'own', GETTER]);",
    ),
    (
        "built-key",
        "Object[['define', 'Property'].join('')](P, 'own', GETTER);",
    ),
    (
        "passed-on",
        "(function (d, p) { d(p, 'own', GETTER); })(Object.defineProperty, P);",
    ),
];

const UNNAMED: &str = "var P = ({})[Date.now() > 0 ? '__proto__' : 'z']; P.__defineGetter__('own', function () { return this; });";

const USES: [(&str, &str); 3] = [
    ("table", "function w(c) { const f = { TXMeq: function (g, h) { return g * h; }, osGin: function (g, h) { return g <= h; } }; if (f.osGin(c, 1)) { return 1; } else { f.own.TXMeq = function (g, h) { return g + h; }; return f.TXMeq(c, w(c - 1)); } }\nconsole.log(w(5), w(3));"),
    ("array-unknown-key", "const t = ['old', 'x']; const k = process.argv.length > 99 ? 'zz' : 'own';\nfunction w() { return t[0] + t[1]; }\nt[k][0] = 'new';\nconsole.log(w());"),
    ("helper-hands-out", "(function () { const t = { a: 'old', b: 'x' };\nfunction dec(k) { return t[k]; }\ndec('own').a = 'new';\nconsole.log(dec('a'), dec('b')); })();"),
];

const MORE_USES: [(&str, &str); 2] = [
    ("helper", "const t = { a: 'old', b: 'x' };\nfunction w() { return t.a + t.b; }\nt.own.a = 'new';\nconsole.log(w());"),
    ("helper-unknown-key", "const t = { a: 'old', b: 'x' }; const k = process.argv.length > 99 ? 'zz' : 'own';\nfunction w() { return t.a + t.b; }\nt[k].a = 'new';\nconsole.log(w());"),
];

const KEYED_LITERALS: [(&str, &str); 2] = [
    ("literal-unknown-key", "function w(k) { const t = { a: 'old', b: 'x' }; t[k].a = 'new'; return t.a + t.b; }\nconsole.log(w('own'));"),
    ("literal-unknown-key-kept", "function w(k) { const t = { a: 'old', b: 'x' }; const u = t[k]; u.a = 'new'; return t.a + t.b; }\nconsole.log(w('own'));"),
];

fn installed(route: &str, definer: &str) -> String {
    format!("{route}\n{}", definer.replace("GETTER", GETTER))
}

fn programs() -> Vec<(String, String)> {
    let by_route = ROUTES.map(|(label, route)| (label.to_string(), installed(route, DIRECT)));
    let by_definer = DEFINERS.map(|(label, definer)| {
        let label = format!("{label}-definer");
        (label, installed(ROUTES[0].1, definer))
    });
    by_route
        .into_iter()
        .chain(by_definer)
        .flat_map(|(label, before)| {
            USES.map(|(used, source)| (format!("{label}/{used}"), format!("{before}\n{source}")))
        })
        .chain(MORE_USES.map(|(used, source)| {
            let before = installed(ROUTES[0].1, DIRECT);
            (used.to_string(), format!("{before}\n{source}"))
        }))
        .collect()
}

fn options(unsafe_transforms: bool) -> Options {
    Options {
        unsafe_transforms,
        ..Options::default()
    }
}

fn code(source: &str, unsafe_transforms: bool) -> String {
    Pipeline::new(options(unsafe_transforms))
        .run(source)
        .code()
        .to_string()
}

fn codes(sources: &[String], unsafe_transforms: bool) -> Vec<String> {
    let sources: Vec<&str> = sources.iter().map(String::as_str).collect();
    let options = Options {
        unpack: false,
        ..options(unsafe_transforms)
    };
    Pipeline::new(options).run_many(&sources).codes
}

fn assert_prints_the_same(rows: &[(String, String)]) {
    let Some(node) = node_or_skip() else {
        return;
    };
    let modes: [Mode<'_>; 2] = [
        ("default", &|source| code(source, false)),
        ("unsafe", &|source| code(source, true)),
    ];
    let wrong = mismatches(&node, rows, &modes);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_table_a_getter_can_hand_out_stays_however_the_getter_was_installed() {
    assert_prints_the_same(&programs());
}

#[test]
fn the_default_lane_keeps_a_literal_read_by_an_unknown_key() {
    let Some(node) = node_or_skip() else {
        return;
    };
    let rows = KEYED_LITERALS.map(|(label, source)| {
        let before = installed(ROUTES[0].1, DIRECT);
        (label.to_string(), format!("{before}\n{source}"))
    });
    let modes: [Mode<'_>; 1] = [("default", &|source| code(source, false))];
    let wrong = mismatches(&node, &rows, &modes);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_table_a_getter_from_another_script_can_hand_out_stays() {
    let Some(node) = node_or_skip() else {
        return;
    };
    let runs: Vec<Vec<String>> = ROUTES
        .iter()
        .flat_map(|(_, route)| {
            USES.map(|(_, source)| vec![installed(route, DIRECT), source.to_string()])
        })
        .chain(USES.map(|(_, source)| vec![UNNAMED.to_string(), source.to_string()]))
        .collect();
    for unsafe_transforms in [false, true] {
        let wrong = script_mismatches(&node, &runs, &|scripts| codes(scripts, unsafe_transforms));
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }
}

const HELPER: &str = "var t = { a: 'old', b: 'x' };\nfunction dec(k) { return t[k]; }";

#[test]
fn a_helper_something_else_can_call_by_name_keeps_its_table() {
    let before = installed(ROUTES[0].1, DIRECT);
    let calls = [
        "globalThis.dec && (globalThis.dec('own').a = 'new');",
        "Reflect.get(globalThis, 'dec') && (Reflect.get(globalThis, 'dec')('own').a = 'new');",
        "eval('dec(\"own\").a = \"new\"');",
        "eval(Date.now() > 0 ? 'dec(\"own\").a = \"new\"' : '');",
        "(0, eval)('typeof dec === \"function\" && (dec(\"own\").a = \"new\")');",
        "try { Function(Date.now() > 0 ? 'dec(\"own\").a = \"new\"' : '')(); } catch (e) {}",
        "with ({ z: 1 }) { dec('own').a = 'new'; }",
        "with (t) { own.a = 'new'; }",
        "var got; function cal(k) { got = arguments.callee; return t[k]; } cal('a'); got('own').a = 'new';",
        "var got; Object.defineProperty(Object.prototype, 'spy', { configurable: true, get: function spy() { got = spy.caller; return 's'; } }); dec('spy'); got('own').a = 'new';",
        "var got; dec({ toString: function ts() { got = ts.caller; return 'a'; } }); got('own').a = 'new';",
        "var old = Error.prepareStackTrace, seen; Error.prepareStackTrace = function (e, s) { return s.map(function (c) { return c.getFunction(); }); }; dec({ toString: function () { seen = new Error().stack; return 'a'; } }); Error.prepareStackTrace = old; seen.forEach(function (f) { if (f && f.name === 'dec') { f('own').a = 'new'; } });",
        "if (typeof module !== 'undefined') { module.exports.dec = dec; module.exports.dec('own').a = 'new'; }",
        "dec.call(null, 'own').a = 'new';",
        "(function (f) { f('own').a = 'new'; })(dec);",
        "dec(process.argv.length > 99 ? 'a' : 'own').a = 'new';",
    ];
    let rows: Vec<(String, String)> = calls
        .iter()
        .map(|call| {
            let source = format!("{before}\n{HELPER}\n{call}\nconsole.log(dec('a'), dec('b'));");
            ((*call).to_string(), source)
        })
        .collect();
    assert_prints_the_same(&rows);
    let Some(node) = node_or_skip() else {
        return;
    };
    let runs = vec![vec![
        format!("{before}\n{HELPER}\nfunction show() {{ console.log(dec('a'), dec('b')); }}"),
        "dec('own').a = 'new';\nshow();".to_string(),
    ]];
    for unsafe_transforms in [false, true] {
        let wrong = script_mismatches(&node, &runs, &|scripts| codes(scripts, unsafe_transforms));
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }
}

#[test]
fn a_table_read_through_the_key_of_a_changed_table_stays() {
    let before = installed(ROUTES[0].1, DIRECT);
    let source = format!(
        "(function () {{ {before}\nconst s = {{ x: 'a' }}; const t = {{ a: 'old', b: 'x' }};\nfunction dec(k) {{ return t[s[k]]; }}\nfunction get(k) {{ return t[k]; }}\ns.own.x = 'own';\ndec('x').a = 'new';\nconsole.log(get('a'), get('b')); }})();"
    );
    assert_prints_the_same(&[("chained".to_string(), source)]);
}

#[test]
fn an_exported_helper_keeps_its_table() {
    let exports = [
        "export function dec(k) { return t[k]; }",
        "export const dec = (k) => t[k];",
        "function dec(k) { return t[k]; }\nexport { dec };",
        "function dec(k) { return t[k]; }\nexport { dec as other };",
        "function dec(k) { return t[k]; }\nexport default dec;",
        "export default function dec(k) { return t[k]; }",
        "function dec(k) { return t[k]; }\nexport { t };",
    ];
    let before = installed(ROUTES[0].1, DIRECT);
    for export in exports {
        let source = format!(
            "{before}\nconst t = {{ a: 'old', b: 'x' }};\n{export}\nexport function show() {{ console.log(dec('a')); }}"
        );
        for unsafe_transforms in [false, true] {
            let out = code(&source, unsafe_transforms);
            assert!(
                !out.contains("console.log(\"old\")"),
                "{unsafe_transforms} {export}:\n{out}"
            );
        }
    }
}

#[test]
fn a_helper_whose_calls_are_all_known_still_folds() {
    let sources = [
        "const t = ['hello', 'log'];\nconst dec = (a) => t[a - 5];\nconsole[dec(6)](dec(5));",
        "const t = { greet: 'hello', 1: 'log' };\nconst dec = (k) => t[k];\nconsole[dec(1)](dec('greet'));",
    ];
    for source in sources {
        assert_prints_the_same(&[(source.to_string(), source.to_string())]);
        for unsafe_transforms in [false, true] {
            let out = code(source, unsafe_transforms);
            assert!(
                out.contains("console.log(\"hello\");"),
                "{unsafe_transforms}:\n{out}"
            );
        }
    }
}
