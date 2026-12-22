use untwist::libraries::{keys_for, wanted_printed, PrintedKeys};
use untwist::{Options, Output, Pipeline};
use untwist_rename::library::audit::{audit_keys_for_tests, key_checks_for_tests};
use untwist_testing::{js_files_in, read_workspace_file};

const INPUTS: [&str; 12] = [
    "fixtures/libraries/babel-helpers",
    "fixtures/libraries/babel-runtime",
    "fixtures/libraries/core-js",
    "fixtures/libraries/regenerator-runtime",
    "fixtures/libraries/swc-helpers",
    "fixtures/libraries/swc-inline",
    "fixtures/libraries/tslib",
    "fixtures/library-collection/inputs",
    "fixtures/self-defending",
    "fixtures/obfuscators",
    "fixtures/layers",
    "fixtures/obfuscated",
];

const NESTED_SEQUENCE_FIXTURES: [&str; 9] = [
    "medium--regenerator-1.js",
    "medium--regenerator-2.js",
    "medium--regenerator-3.js",
    "hard--regenerator-1.js",
    "medium--classes-3.js",
    "medium-no-scopeDeepen--mixed-1.js",
    "medium-only-opaquePredicate--classes-1.js",
    "medium-only-opaquePredicate--strings-1.js",
    "hard-only-opaquePredicate--classes-1.js",
];

const NESTED_SEQUENCES: [&str; 19] = [
    "console.log(function (f) { return { [0 - 1]: f, a: f }; });",
    "console.log(function (c, f, g) { return f((f(1), (f(2), g)), c); });",
    "console.log(function (c, f, g) { return f(((f(1), f(2)), g), c); });",
    "console.log(function (f) { return f(1), (f(2), (f(3), f(4))); });",
    "console.log(function (f) { return ((f(1), f(2)), f(3)), f(4); });",
    "console.log(function (f, x) { for (f(1), (x = 2, f(3)); (f(4), (f(5), x)); f(6), (f(7), x--)) f(x); });",
    "console.log(function (f, x) { return `${(f(1), (f(2), x))}`; });",
    "console.log(function (f, x) { return [(f(1), (f(2), x)), { a: (f(3), (f(4), x)) }]; });",
    "console.log(function (f) { return class { a = (f(1), (f(2), f(3))); [(f(4), (f(5), f(6)))]() {} }; });",
    "console.log(function (f, x = (f(1), (f(2), f(3)))) { return x; });",
    "console.log(function* (f) { yield (f(1), (f(2), f(3))); });",
    "console.log(async function (f) { await (f(1), (f(2), f(3))); });",
    "console.log(function (f) { throw (f(1), (f(2), f(3))); });",
    "console.log(function (f) { if ((f(1), (f(2), f(3)))) f(4); while ((f(5), (f(6), f(7)))) f(8); });",
    "console.log(function (a, c) { return (0, (0, a.b))(c); });",
    "console.log((f) => (f(1), (f(2), f(3))));",
    "var exported = {}, ran; function load() { if (ran) return exported; ((ran = 1, exported.a = 1), exported.b = 2), (exported.c = 3, exported = { d: exported }); }\nconsole.log(load);",
    "var held = {}, seen; var own = function () { if (seen) return held; seen = 1, (held.a = 1, held = { b: held }); }();\nconsole.log(own);",
    "var kept = {}, done; (function () { if (done) return kept; (done = 1, kept.a = 1), (kept.b = 2, kept.c = 3); return kept; })();\nconsole.log(kept);",
];

fn run(source: &str, unsafe_transforms: bool, library_keys: bool) -> Output {
    Pipeline::new(Options {
        unsafe_transforms,
        library_keys,
        ..Options::default()
    })
    .run(source)
}

fn messages(output: &Output) -> Vec<&str> {
    output
        .notes
        .iter()
        .map(|note| note.message.as_str())
        .collect()
}

fn printed_keys_agree(name: &str, source: &str, unsafe_transforms: bool) -> bool {
    let plain = run(source, unsafe_transforms, false);
    let keyed = run(source, unsafe_transforms, true);
    assert_eq!(keyed.codes, plain.codes, "{name}");
    assert_eq!(messages(&keyed), messages(&plain), "{name}");
    assert_eq!(plain.library_keys, None, "{name}");
    let stdout = format!("{}\n", keyed.code());
    wanted_printed(&stdout, keyed.library_keys.as_ref());
    let Some(keys) = keyed.library_keys.as_ref() else {
        return false;
    };
    assert_eq!(keys.for_text(&stdout), Some(&keys_for(&stdout)), "{name}");
    true
}

#[test]
fn the_keys_of_each_printed_program_are_the_keys_of_its_printed_text() {
    audit_keys_for_tests(true);
    let inputs: Vec<(String, String)> = INPUTS.iter().flat_map(|dir| js_files_in(dir)).collect();
    assert!(inputs.len() > 100, "{}", inputs.len());
    let before = key_checks_for_tests();
    let mut kept = 0;
    for unsafe_transforms in [false, true] {
        for (name, source) in &inputs {
            kept += usize::from(printed_keys_agree(name, source, unsafe_transforms));
        }
    }
    assert!(kept > inputs.len(), "{kept}");
    assert!(key_checks_for_tests() >= before + kept as u64);
    let forged = PrintedKeys::of_text_for_tests(
        "function f(a) { return a + 1; }",
        "function g(a, b) { return [a, b]; }",
    );
    let caught = std::panic::catch_unwind(|| {
        wanted_printed("function g(a, b) { return [a, b]; }", Some(&forged))
    });
    audit_keys_for_tests(false);
    assert!(caught.is_err());
}

#[test]
fn printed_keys_answer_only_for_the_text_they_were_printed_as() {
    let output = run(
        "var a = function () { return 1; };\nconsole.log(a());",
        false,
        true,
    );
    let keys = output.library_keys.as_ref().expect("printed keys");
    let code = output.code();
    assert_eq!(keys.for_text(code), Some(&keys_for(code)));
    assert!(keys.for_text(&format!("{code}\n")).is_some());
    assert!(keys.for_text(&format!("{code}\n\n")).is_none());
    assert!(keys.for_text("var b = 2;").is_none());
}

#[test]
fn a_run_of_several_inputs_keeps_no_printed_keys() {
    let output = Pipeline::new(Options {
        library_keys: true,
        ..Options::default()
    })
    .run_many(&["var a = 1;", "var b = 2;"]);
    assert_eq!(output.library_keys, None);
}

#[test]
fn printed_keys_survive_a_respelled_string_but_not_a_respelled_template() {
    let string = run("var s = \"a\u{1}b\";\nconsole.log(s, s);", false, true);
    let stdout = format!("{}\n", string.code());
    assert!(
        stdout.contains("\\x01") || stdout.contains("\\u0001"),
        "{stdout}"
    );
    let keys = string.library_keys.as_ref().expect("printed keys");
    assert_eq!(keys.for_text(&stdout), Some(&keys_for(&stdout)));
    let template = run("console.log(`a\u{1}b${globalThis.x}`);", false, true);
    assert!(template.library_keys.is_none(), "{}", template.code());
}

#[test]
fn printed_keys_read_folded_numbers_and_rebuilt_shells_as_the_printed_text_does() {
    let sources = [
        "var a = 2 - 7;\nconsole.log(a * (0 - 3), -a, x & -65536, void -1, !-0, -1 === x);",
        "function f(x) {\n  if (x & 32768) {\n    return x | 4294901760;\n  }\n  return [x | 0xffff0000, ~0, 0x80000000 | 0, -0x10];\n}\nconsole.log(f(1));",
        "console.log(0 / 0, 1 / 0, -1 / 0, -0, 2n - 5n);",
        "(function () {\n  var b = 1 - 9;\n  var f = function () { return b; };\n  console.log(b, f);\n})();",
    ];
    for source in sources {
        for unsafe_transforms in [false, true] {
            let output = run(source, unsafe_transforms, true);
            let stdout = format!("{}\n", output.code());
            let keys = output.library_keys.as_ref().expect("printed keys");
            assert_eq!(keys.for_text(&stdout), Some(&keys_for(&stdout)), "{stdout}");
        }
    }
}

#[test]
fn printed_keys_follow_the_printed_nesting_of_a_rebuilt_shell() {
    let inputs: Vec<(String, String)> = [
        "fixtures/rollup-commonjs/formats",
        "fixtures/library-collection/inputs",
        "fixtures/libraries/core-js",
    ]
    .iter()
    .flat_map(|dir| js_files_in(dir))
    .collect();
    let mut kept = 0;
    for (name, source) in &inputs {
        let shelled = format!("(function anonymous(first, second\n) {{\n{source}\n}})\n");
        for unsafe_transforms in [false, true] {
            kept += usize::from(printed_keys_agree(name, &shelled, unsafe_transforms));
        }
    }
    assert!(kept > inputs.len(), "{kept}");
}

fn as_parsed(source: &str) -> Output {
    Pipeline::new(Options {
        deobfuscate: false,
        unminify: false,
        unpack: false,
        library_keys: true,
        ..Options::default()
    })
    .run(source)
}

#[test]
fn printed_keys_read_a_nested_comma_expression_as_the_printed_text_does() {
    for source in NESTED_SEQUENCES {
        for output in [
            as_parsed(source),
            run(source, false, true),
            run(source, true, true),
        ] {
            let stdout = format!("{}\n", output.code());
            let keys = output.library_keys.as_ref().expect("printed keys");
            assert_eq!(keys.for_text(&stdout), Some(&keys_for(&stdout)), "{stdout}");
        }
    }
}

#[test]
fn printed_keys_agree_on_the_afterpack_options_that_print_nested_comma_expressions() {
    for name in NESTED_SEQUENCE_FIXTURES {
        let source = read_workspace_file("fixtures/afterpack-options", name);
        for unsafe_transforms in [false, true] {
            assert!(printed_keys_agree(name, &source, unsafe_transforms));
        }
    }
}

const PARENTHESIZED_JSX: [&str; 5] = [
    "console.log(function (f) { return <b a={(f(1), f(2))} />; });",
    "console.log(function (f) { return <b>{(f(1), f(2))}</b>; });",
    "console.log(function (f) { return (<b a={f} />)[0]; });",
    "console.log(function (f) { return (<b>t</b>)?.a.b; });",
    "console.log(function (f) { return f + (<b a={f} />) < f(1); });",
];

#[test]
fn printed_keys_read_parenthesized_jsx_as_the_printed_text_does() {
    for source in PARENTHESIZED_JSX {
        for output in [
            as_parsed(source),
            run(source, false, true),
            run(source, true, true),
        ] {
            let stdout = format!("{}\n", output.code());
            let keys = output.library_keys.as_ref().expect("printed keys");
            assert_eq!(keys.for_text(&stdout), Some(&keys_for(&stdout)), "{stdout}");
        }
    }
}
