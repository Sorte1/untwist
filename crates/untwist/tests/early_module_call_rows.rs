use std::path::Path;

use untwist::{Options, Pipeline};
use untwist_testing::node::run;
use untwist_testing::node_rows::node_or_skip;

const DECODER: &str = r#"function decoder(index) { index = index - 0; const words = table(); return words[index]; }
function table() { const words = ["1", "3", "hello", "world"]; table = function () { return words; }; return table(); }
"#;
const ROTATOR: &str = r#"(function (words, target) {
  const list = words();
  while (true) {
    try {
      if (parseInt(decoder(0)) === target) break;
      list.push(list.shift());
    } catch (e) {
      list.push(list.shift());
    }
  }
})(table, 3);
"#;
const PARTNER: &str = r#"import { show } from "./main.mjs";
let seen;
try { seen = show(); } catch (e) { seen = e.name; }
console.log("early", seen);
export const partner = "partner";
"#;
const IMPORT: &str = "import { partner } from \"./partner.mjs\";\n";
const QUIET_PARTNER: &str = "export const partner = \"partner\";\n";
const SUPPORT: [(&str, &str); 2] = [
    (
        "rates.mjs",
        "export function rate(k) { return k.length; }\n",
    ),
    ("partner.mjs", QUIET_PARTNER),
];

const OBFUSCATED: [(&str, &str, &str); 7] = [
    (
        "default options",
        include_str!("data/obfuscated_modules/defaults_cart.mjs"),
        "standard rate",
    ),
    (
        "function wrappers",
        include_str!("data/obfuscated_modules/function_wrappers_default_export.mjs"),
        "speaking rate",
    ),
    (
        "rc4",
        include_str!("data/obfuscated_modules/rc4_export_list.mjs"),
        "second name",
    ),
    (
        "a rotator without an alias",
        include_str!("data/obfuscated_modules/rotator_only_greeting.mjs"),
        "sweep rate",
    ),
    (
        "control flow flattening",
        include_str!("data/obfuscated_modules/control_flow_strings.mjs"),
        "sweep rate",
    ),
    (
        "an alias without a rotator",
        include_str!("data/obfuscated_modules/alias_only_export_list.mjs"),
        "second name",
    ),
    (
        "medium preset",
        include_str!("data/obfuscated_modules/medium_preset_cart.mjs"),
        "standard rate",
    ),
];

fn alias_program() -> String {
    format!(
        "{DECODER}const alias = decoder;\n{IMPORT}export function show() {{ return alias(3); }}\nconsole.log(show(), partner);\n"
    )
}

fn rotator_program() -> String {
    format!(
        "{ROTATOR}{IMPORT}{DECODER}export function show() {{ return decoder(1); }}\nconsole.log(show(), partner);\n"
    )
}

fn beside_the_decoder(declared: &str, shown: &str) -> String {
    format!(
        "{DECODER}const alias = decoder;\n{declared}\n{IMPORT}export function show() {{ return {shown}; }}\nconsole.log(alias(3), show(), partner);\n"
    )
}

fn lane(source: &str, unsafe_transforms: bool) -> String {
    Pipeline::new(Options {
        unsafe_transforms,
        ..Options::default()
    })
    .run(source)
    .code()
    .to_string()
}

fn printed(node: &Path, main: &str, others: &[(&str, &str)]) -> String {
    let dir = tempfile::tempdir().unwrap();
    for (name, text) in others {
        std::fs::write(dir.path().join(name), text).unwrap();
    }
    let path = dir.path().join("main.mjs");
    std::fs::write(&path, main).unwrap();
    let seen = run(node, &path).unwrap().expect("the program finishes");
    assert_eq!(seen.exit, Some(0), "{main}\n{}", seen.stderr);
    seen.stdout
}

fn calls_left(code: &str) -> usize {
    code.match_indices("_0x")
        .filter(|(at, _)| {
            code[at + 3..]
                .trim_start_matches(|c: char| c.is_ascii_hexdigit())
                .starts_with('(')
        })
        .count()
}

#[test]
fn an_exported_function_called_early_still_fails_in_the_default_lane() {
    let Some(node) = node_or_skip() else {
        return;
    };
    let circular = [("partner.mjs", PARTNER)];
    for (source, early) in [
        (alias_program(), "early ReferenceError\n"),
        (rotator_program(), "early 3\n"),
    ] {
        let expected = printed(&node, &source, &circular);
        assert!(expected.starts_with(early), "{expected}");
        let code = lane(&source, false);
        assert_eq!(printed(&node, &code, &circular), expected, "{code}");
    }
}

#[test]
fn an_exported_function_called_early_prints_the_decoded_string_as_the_unsafe_premise_states() {
    let Some(node) = node_or_skip() else {
        return;
    };
    let circular = [("partner.mjs", PARTNER)];
    for (source, early, decoded) in [
        (alias_program(), "early ReferenceError\n", "early world\n"),
        (rotator_program(), "early 3\n", "early hello\n"),
    ] {
        let expected = printed(&node, &source, &circular);
        let code = lane(&source, true);
        assert!(!code.contains("decoder"), "{code}");
        assert_eq!(
            printed(&node, &code, &circular),
            expected.replacen(early, decoded, 1),
            "{code}"
        );
        let quiet = [("partner.mjs", QUIET_PARTNER)];
        assert_eq!(
            printed(&node, &code, &quiet),
            printed(&node, &source, &quiet),
            "{code}"
        );
    }
}

#[test]
fn constants_and_functions_beside_the_decoder_still_fail_early_in_both_lanes() {
    let Some(node) = node_or_skip() else {
        return;
    };
    let circular = [("partner.mjs", PARTNER)];
    for (declared, shown, early) in [
        ("const five = 5;", "five + 1", "early ReferenceError\n"),
        ("var five = 5;", "five + 1", "early NaN\n"),
        (
            "function plain(x) { return x + 1; }\nconst same = plain;",
            "same(1)",
            "early ReferenceError\n",
        ),
        (
            "const add = function (a, b) { return a + b; };",
            "add(1, 2)",
            "early ReferenceError\n",
        ),
        (
            "const add = function (a, b) { return a + b; };\nfunction inner() { return add(1, 2); }",
            "inner()",
            "early ReferenceError\n",
        ),
    ] {
        let source = beside_the_decoder(declared, shown);
        let expected = printed(&node, &source, &circular);
        assert!(expected.starts_with(early), "{source}\n{expected}");
        for unsafe_transforms in [false, true] {
            let code = lane(&source, unsafe_transforms);
            assert_eq!(
                printed(&node, &code, &circular),
                expected,
                "unsafe {unsafe_transforms}\n{code}"
            );
        }
    }
}

#[test]
fn obfuscated_modules_that_export_functions_and_import_a_file_decode_under_unsafe() {
    let node = node_or_skip();
    for (label, source, string) in OBFUSCATED {
        let code = lane(source, true);
        assert_eq!(calls_left(&code), 0, "{label}\n{code}");
        assert!(code.contains(string), "{label}\n{code}");
        assert!(!code.contains("parseInt"), "{label}\n{code}");
        if let Some(node) = &node {
            assert_eq!(
                printed(node, &code, &SUPPORT),
                printed(node, source, &SUPPORT),
                "{label}\n{code}"
            );
        }
    }
}
