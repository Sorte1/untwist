use std::path::{Path, PathBuf};

use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{mismatches, node_or_skip, Mode};

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/r19c-shapes")
}

fn programs(dir: &Path) -> Vec<(String, String)> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(dir)
        .expect("fixtures")
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .collect();
    found.sort();
    found
        .into_iter()
        .map(|path| {
            let name = path.file_name().unwrap().to_string_lossy().to_string();
            (name, std::fs::read_to_string(&path).expect("repro"))
        })
        .collect()
}

fn single(unsafe_transforms: bool) -> impl Fn(&str) -> String {
    move |source| {
        Pipeline::new(Options {
            unpack: false,
            unsafe_transforms,
            ..Options::default()
        })
        .run(source)
        .code()
        .to_string()
    }
}

fn agree(dir: &str, count: usize) {
    let Some(node) = node_or_skip() else {
        return;
    };
    let programs = programs(&fixtures().join(dir));
    assert_eq!(programs.len(), count);
    let safe = single(false);
    let unsafe_lane = single(true);
    let modes: [Mode<'_>; 2] = [("default", &safe), ("unsafe", &unsafe_lane)];
    let wrong = mismatches(&node, &programs, &modes);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn every_tidy_and_array_source_repro_prints_the_same_in_both_lanes() {
    agree("tidy", 6);
}

#[test]
fn a_classic_script_global_lead_target_prints_the_same_in_both_lanes() {
    agree("script", 1);
}

#[test]
fn a_shorthand_assignment_target_keeps_its_key() {
    let source = "function f(a) { var n = a.length; a = 1; ({ a } = { a: n + 40 }); return a; }\nconsole.log(f(\"xx\"));\n";
    for unsafe_transforms in [false, true] {
        let code = single(unsafe_transforms)(source);
        assert!(
            !code.contains("a_2__ }") && !code.contains("{a_2__}"),
            "{code}"
        );
    }
}

#[test]
fn a_top_level_window_property_stays_inside_its_lead() {
    let source = "var name;\nfunction cfg() { return { x: 1 }; }\nif ((name = cfg()).x) console.log(name.x);\nvar status;\nconsole.log((status = cfg()).x);\n";
    for unsafe_transforms in [false, true] {
        let code = single(unsafe_transforms)(source);
        assert!(code.contains("(name = cfg()).x"), "{code}");
        assert!(code.contains("(status = cfg()).x"), "{code}");
    }
}

#[test]
fn a_module_level_lead_still_moves() {
    let source = "export let box;\nfunction cfg() { return { x: 1 }; }\nif ((box = cfg()).x) console.log(box.x);\n";
    let code = single(false)(source);
    assert!(code.contains("box = cfg();"), "{code}");
}
