use std::path::Path;
use std::process::Command;

use untwist_core::pass::{PassCtor, PassOptions};
use untwist_testing::node_rows::node_or_skip;
use untwist_testing::{transform_report, Allocator};
use untwist_unminify::{transpile_ctors, unminify_ctors, untranspile_ctors};

const ARRAY: &str = r#"var __spreadArray = (this && this.__spreadArray) || function (to, from, pack) {
    if (pack || arguments.length === 2) for (var i = 0, l = from.length, ar; i < l; i++) {
        if (ar || !(i in from)) {
            if (!ar) ar = Array.prototype.slice.call(from, 0, i);
            ar[i] = from[i];
        }
    }
    return to.concat(ar || Array.prototype.slice.call(from));
};
"#;
const MAKE: &str = "function make(a, b) { return __spreadArray([a], [b], false).length; }\n";
const CALLS_MAKE: &str = "import { make } from \"./a.mjs\";\nexport var seen; try { seen = make(1, 2); } catch (e) { seen = \"threw \" + e.constructor.name; }\n";
const THROWS: &str = "threw TypeError\n";

fn ctors<'a>() -> Vec<PassCtor<'a>> {
    let mut ctors = transpile_ctors();
    ctors.extend(unminify_ctors());
    ctors.extend(untranspile_ctors());
    ctors
}

fn run(source: &str, unsafe_transforms: bool) -> String {
    let alloc = Allocator::default();
    let options = PassOptions {
        unsafe_transforms,
        extended: true,
        ..PassOptions::default()
    };
    transform_report(&alloc, source, &ctors(), options).0
}

fn converted(code: &str) -> bool {
    !code.contains("__spreadArray([")
}

fn printed(main: &str, others: &[(&str, &str)]) -> Option<String> {
    let node = node_or_skip()?;
    let dir = tempfile::tempdir().unwrap();
    for (name, text) in others.iter().chain([&("a.mjs", main)]) {
        let path = dir.path().join(name);
        std::fs::create_dir_all(path.parent().unwrap_or(Path::new("."))).unwrap();
        std::fs::write(path, text).unwrap();
    }
    let output = Command::new(node)
        .arg("a.mjs")
        .current_dir(dir.path())
        .output()
        .unwrap();
    Some(String::from_utf8(output.stdout).unwrap())
}

fn assert_kept(source: &str, others: &[(&str, &str)]) {
    let expected = printed(source, others);
    assert!(
        expected.as_deref().is_none_or(|text| text == THROWS),
        "{source}\n{expected:?}"
    );
    for unsafe_transforms in [false, true] {
        let code = run(source, unsafe_transforms);
        assert!(!converted(&code), "unsafe {unsafe_transforms}\n{code}");
        assert_eq!(printed(&code, others), expected, "{code}");
    }
}

fn assert_converts(source: &str, others: &[(&str, &str)], shown: &str) {
    let expected = printed(source, others);
    assert!(
        expected.as_deref().is_none_or(|text| text == shown),
        "{source}\n{expected:?}"
    );
    for unsafe_transforms in [false, true] {
        let code = run(source, unsafe_transforms);
        assert!(converted(&code), "unsafe {unsafe_transforms}\n{code}");
        assert_eq!(printed(&code, others), expected, "{code}");
    }
}

#[test]
fn an_exported_function_a_circular_import_calls_early_keeps_its_helper() {
    let import = "import { seen } from \"./b.mjs\";\n";
    let show = "console.log(seen);\n";
    let renamed = CALLS_MAKE.replace("{ make }", "{ other as make }");
    let default = CALLS_MAKE.replace("{ make }", "make");
    let through = format!("{import}{ARRAY}{MAKE}function outer(a, b) {{ return make(a, b); }}\nexport {{ outer as other }};\n{show}");
    for (source, other) in [
        (format!("{import}{ARRAY}export {MAKE}{show}"), CALLS_MAKE),
        (
            format!("{import}{ARRAY}{MAKE}export {{ make }};\n{show}"),
            CALLS_MAKE,
        ),
        (
            format!("{import}{ARRAY}{MAKE}export {{ make as other }};\n{show}"),
            renamed.as_str(),
        ),
        (
            format!("{import}{ARRAY}{MAKE}export {{ make as default }};\n{show}"),
            default.as_str(),
        ),
        (
            format!("{import}{ARRAY}export default {MAKE}{show}"),
            default.as_str(),
        ),
        (
            format!(
                "{import}{ARRAY}export default {}{show}",
                MAKE.replace("make", "")
            ),
            default.as_str(),
        ),
        (through, renamed.as_str()),
        (
            format!("{ARRAY}export {MAKE}console.log(seen);\n{import}"),
            CALLS_MAKE,
        ),
        (
            format!("{ARRAY}export {MAKE}import * as b from \"./b.mjs\";\nconsole.log(b.seen);\n"),
            CALLS_MAKE,
        ),
    ] {
        assert_kept(&source, &[("b.mjs", other)]);
    }
}

#[test]
fn a_package_that_imports_the_file_back_keeps_the_helper() {
    let source =
        format!("import {{ seen }} from \"peer\";\n{ARRAY}export {MAKE}console.log(seen);\n");
    let peer = CALLS_MAKE.replace("./a.mjs", "../../a.mjs");
    assert_kept(
        &source,
        &[
            (
                "node_modules/peer/package.json",
                "{\"name\":\"peer\",\"type\":\"module\",\"exports\":\"./index.js\"}",
            ),
            ("node_modules/peer/index.js", &peer),
        ],
    );
}

#[test]
fn an_export_from_and_an_export_star_count_as_imports() {
    for front in [
        "export { seen } from \"./b.mjs\";\n",
        "export * from \"./b.mjs\";\n",
    ] {
        let source = format!("{front}{ARRAY}export {MAKE}");
        for unsafe_transforms in [false, true] {
            assert!(!converted(&run(&source, unsafe_transforms)), "{source}");
        }
    }
}

#[test]
fn an_exported_object_or_class_is_not_there_before_the_helper_is() {
    let import = "import { seen } from \"./b.mjs\";\n";
    let calls = CALLS_MAKE
        .replace("{ make }", "{ api }")
        .replace("make(1, 2)", "api.make(1, 2)");
    let late = "console.log(seen, api.make(1, 2));\n";
    for (api, shown) in [
        ("export const api = { make };\n", "threw ReferenceError 2\n"),
        ("export var api = { make };\n", "threw TypeError 2\n"),
        (
            "export class api { static make(a, b) { return make(a, b); } }\n",
            "threw ReferenceError 2\n",
        ),
        (
            "const api = { make };\nexport { api };\n",
            "threw ReferenceError 2\n",
        ),
    ] {
        let source = format!("{import}{ARRAY}{MAKE}{api}{late}");
        assert_converts(&source, &[("b.mjs", &calls)], shown);
    }
}

#[test]
fn an_exported_function_that_returns_an_object_with_the_function_keeps_the_helper() {
    let source = format!("import {{ seen }} from \"./b.mjs\";\n{ARRAY}{MAKE}export function api() {{ return {{ make }}; }}\nconsole.log(seen);\n");
    let calls = CALLS_MAKE
        .replace("{ make }", "{ api }")
        .replace("make(1, 2)", "api().make(1, 2)");
    assert_kept(&source, &[("b.mjs", &calls)]);
}

#[test]
fn a_file_no_other_file_can_call_early_still_converts() {
    let show = "console.log(make(1, 2));\n";
    let quiet = "export var seen = 1;\n";
    for source in [
        format!("{ARRAY}export {MAKE}{show}"),
        format!("import fs from \"node:fs\";\nimport path from \"path\";\n{ARRAY}export {MAKE}{show}"),
        format!("import {{ seen }} from \"./b.mjs\";\n{ARRAY}{MAKE}{show}"),
        format!("import {{ seen }} from \"./b.mjs\";\n{ARRAY}{MAKE}export function other() {{ return 1; }}\n{show}"),
    ] {
        assert_converts(&source, &[("b.mjs", quiet)], "2\n");
    }
}

#[test]
fn a_dynamic_import_of_a_file_that_imports_this_one_waits_for_it() {
    let calls = CALLS_MAKE.replace("export var seen;", "var seen;") + "console.log(seen);\n";
    let source = format!(
        "{ARRAY}export {MAKE}import(\"./b.mjs\");\nawait null;\nconsole.log(make(1, 2));\n"
    );
    assert_converts(&source, &[("b.mjs", &calls)], "2\n2\n");
}

#[test]
fn code_that_awaits_in_front_converts_only_under_unsafe_when_nothing_can_call_back() {
    let calls = "import { make } from \"./a.mjs\";\nconsole.log(make(1, 2));\n";
    for front in [
        "await null;\n",
        "import(\"./b.mjs\");\nawait null;\n",
        "const later = import(\"./b.mjs\");\nawait new Promise((done) => setTimeout(done, 20));\n",
    ] {
        let source = format!("{front}{ARRAY}export {MAKE}console.log(make(1, 2));\n");
        let others = [("b.mjs", calls)];
        let expected = printed(&source, &others);
        for unsafe_transforms in [false, true] {
            let code = run(&source, unsafe_transforms);
            assert_eq!(converted(&code), unsafe_transforms, "{code}");
            assert_eq!(printed(&code, &others), expected, "{code}");
        }
    }
}

#[test]
fn a_file_loaded_while_this_one_awaits_can_call_what_the_front_gave_it() {
    let calls = "try { console.log(globalThis.held(1, 2)); } catch (e) { console.log(\"threw \" + e.constructor.name); }\n";
    let source = format!("globalThis.held = make;\nawait import(\"./b.mjs\");\n{ARRAY}{MAKE}");
    assert_kept(&source, &[("b.mjs", calls)]);
}
