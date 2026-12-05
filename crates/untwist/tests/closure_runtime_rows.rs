use std::path::{Path, PathBuf};

use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{self, node_or_skip, Mode};

fn fixture(name: &str) -> String {
    let path: PathBuf = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/closure")
        .join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|err| panic!("{}: {err}", path.display()))
}

fn transformed(unsafe_transforms: bool, text: &str) -> String {
    let options = Options {
        unsafe_transforms,
        unpack: false,
        jsx: false,
        ..Options::default()
    };
    Pipeline::new(options).run(text).code().to_string()
}

fn tampered(name: &str, from: &str, to: &str) -> String {
    let text = fixture(name);
    assert!(text.contains(from), "{name} does not hold {from}");
    text.replacen(from, to, 1)
}

const CLASSES: &str = "simple-es5--class-extends-1.js";
const GLOBAL_READ: &str = "$jscomp.global.Object.defineProperties";
const POLYFILL: &str = "$jscomp.polyfill(";

#[test]
fn the_default_lane_reads_the_global_object_directly_and_drops_inert_polyfills() {
    let code = transformed(false, &fixture(CLASSES));
    assert!(!code.contains(GLOBAL_READ), "{code}");
    assert!(
        code.contains("globalThis.Object.defineProperties"),
        "{code}"
    );
    assert!(!code.contains(POLYFILL), "{code}");
}

#[test]
fn a_modified_global_lookup_keeps_the_namespace_reads() {
    let text = tampered(CLASSES, "c.Math==Math", "c.Math===Math");
    let code = transformed(false, &text);
    assert!(
        code.contains("$jscomp.global.Object.defineProperties"),
        "{code}"
    );
}

#[test]
fn a_program_that_binds_global_this_keeps_the_namespace_reads() {
    let text = format!(
        "{}\nfunction shadow(globalThis) {{ return globalThis; }}\n",
        fixture(CLASSES)
    );
    let code = transformed(false, &text);
    assert!(
        code.contains("$jscomp.global.Object.defineProperties"),
        "{code}"
    );
}

#[test]
fn a_write_into_the_global_through_the_namespace_keeps_its_reads() {
    let text = format!("{}\n$jscomp.global.extra = 1;\n", fixture(CLASSES));
    let code = transformed(false, &text);
    assert!(
        code.contains("$jscomp.global.Object.defineProperties"),
        "{code}"
    );
}

#[test]
fn a_namespace_that_escapes_keeps_everything() {
    let text = format!(
        "{}\nvar alias = $jscomp; console.log(typeof alias.global);\n",
        fixture(CLASSES)
    );
    let code = transformed(false, &text);
    assert!(
        code.contains("$jscomp.global.Object.defineProperties"),
        "{code}"
    );
    assert!(code.contains(POLYFILL), "{code}");
}

#[test]
fn a_modified_polyfill_factory_is_kept() {
    let text = tampered(
        CLASSES,
        "function(a){return a?a:{}}",
        "function(a){return {}}",
    );
    let code = transformed(false, &text);
    assert!(code.contains("$jscomp.polyfill(\"Reflect\""), "{code}");
}

#[test]
fn a_modified_polyfill_registry_keeps_every_registration() {
    let text = tampered(CLASSES, "b!=f&&b!=null&&", "b!==f&&b!=null&&");
    let code = transformed(false, &text);
    assert!(code.contains(POLYFILL), "{code}");
}

#[test]
fn a_modified_renamed_registry_keeps_every_registration_in_advanced_output() {
    let name = "advanced-es5--class-extends-1.js";
    let text = tampered(name, "b!=e&&b!=null&&", "b!==e&&b!=null&&");
    let code = transformed(false, &text);
    assert!(code.contains("k(\"Reflect\""), "{code}");
    let clean = transformed(false, &fixture(name));
    assert!(!clean.contains("(\"Reflect\""), "{clean}");
}

#[test]
fn the_unsafe_lane_turns_iterator_loops_back_into_for_of() {
    let code = transformed(true, &fixture("simple-es5--for-of-1.js"));
    assert!(code.contains("for (var v$jscomp$1 of [1, 2, 3])"), "{code}");
    assert!(!code.contains("$jscomp.iteratorClose"), "{code}");
    let renamed = transformed(true, &fixture("advanced-es5--for-of-1.js"));
    assert!(renamed.contains(" of [1, 2, 3])"), "{renamed}");
}

#[test]
fn the_default_lane_keeps_iterator_loops() {
    let code = transformed(false, &fixture("simple-es5--for-of-1.js"));
    assert!(code.contains("$jscomp.makeIterator"), "{code}");
}

#[test]
fn the_unsafe_lane_removes_a_runtime_nothing_reads() {
    let code = transformed(true, &fixture("simple-es5--class-basic-1.js"));
    assert!(!code.contains("$jscomp"), "{code}");
}

#[test]
fn tampered_programs_still_run_like_node() {
    let Some(node) = node_or_skip() else {
        return;
    };
    let programs: Vec<(String, String)> = vec![
        (
            "global-write".to_string(),
            format!("{}\n$jscomp.global.extra = 1;\n", fixture(CLASSES)),
        ),
        (
            "factory".to_string(),
            tampered(
                CLASSES,
                "function(a){return a?a:{}}",
                "function(a){return {}}",
            ),
        ),
        (
            "registry".to_string(),
            tampered(CLASSES, "b!=f&&b!=null&&", "b!==f&&b!=null&&"),
        ),
    ];
    let run_safe = |text: &str| transformed(false, text);
    let run_unsafe = |text: &str| transformed(true, text);
    let modes: [Mode<'_>; 2] = [("default", &run_safe), ("unsafe", &run_unsafe)];
    let wrong = node_rows::mismatches(&node, &programs, &modes);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
