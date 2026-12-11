use std::path::{Path, PathBuf};

use untwist::{Options, Pipeline, PANICKED, UNPACK_PANICKED};
use untwist_rename::library::audit::{audit_names_for_tests, quiet_hits_for_tests};
use untwist_testing::js_files_in;

const STRIDE: usize = 7;

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures")
}

fn js_below(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries
        .filter_map(|entry| Some(entry.ok()?.path()))
        .collect();
    paths.sort();
    for path in paths {
        if path.is_dir() {
            js_below(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "js") {
            out.push(path);
        }
    }
}

fn library_inputs() -> Vec<(String, String)> {
    let mut paths = Vec::new();
    for dir in ["rollup-commonjs", "libraries", "library-collection"] {
        js_below(&fixtures().join(dir), &mut paths);
    }
    paths
        .into_iter()
        .filter_map(|path| {
            let source = std::fs::read_to_string(&path).ok()?;
            Some((path.display().to_string(), source))
        })
        .collect()
}

fn audited_inputs() -> Vec<(String, String)> {
    let mut inputs = library_inputs();
    inputs.extend(
        js_files_in("fixtures/unpack-bundlers")
            .into_iter()
            .step_by(STRIDE),
    );
    inputs.extend(js_files_in("fixtures/obfuscated"));
    inputs
}

#[test]
fn every_quiet_library_match_equals_a_fresh_match() {
    audit_names_for_tests(true);
    let inputs = audited_inputs();
    assert!(inputs.len() > 400, "{}", inputs.len());
    let before = quiet_hits_for_tests();
    for unsafe_transforms in [false, true] {
        let options = Options {
            unsafe_transforms,
            ..Options::default()
        };
        for (name, source) in &inputs {
            let out = Pipeline::new(options.clone()).run(source);
            let panicked = out
                .notes
                .iter()
                .any(|note| [PANICKED, UNPACK_PANICKED].contains(&note.message.as_str()));
            assert!(!panicked, "{name} (unsafe {unsafe_transforms})");
        }
    }
    assert!(quiet_hits_for_tests() > before);
    audit_names_for_tests(false);
}
