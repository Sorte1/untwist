use untwist::libraries::{keys_for, wanted_printed, PrintedKeys};
use untwist::{Options, Output, Pipeline};
use untwist_rename::library::audit::{audit_keys_for_tests, key_checks_for_tests};
use untwist_testing::js_files_in;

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
