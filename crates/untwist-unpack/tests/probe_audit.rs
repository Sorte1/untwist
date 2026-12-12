use std::path::{Path, PathBuf};

use oxc_allocator::Allocator;
use untwist_core::parse::parse_program;
use untwist_unpack::probe_audit::{audit_probes_for_tests, probe_checks_for_tests};
use untwist_unpack::{holds_a_bundle_with, UnpackOptions};

fn fixtures() -> Vec<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
    let mut files = Vec::new();
    for dir in [
        "reference/unpack",
        "bundle-matrix",
        "browserify-preludes",
        "commonjs",
    ] {
        collect(&root.join(dir), &mut files);
    }
    files.sort();
    files
}

fn collect(dir: &Path, files: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for path in entries.filter_map(Result::ok).map(|entry| entry.path()) {
        match path.is_dir() {
            true => collect(&path, files),
            false if path.extension().is_some_and(|ext| ext == "js") => files.push(path),
            false => {}
        }
    }
}

fn held(path: &Path) -> bool {
    let source = std::fs::read_to_string(path).expect("a fixture");
    let alloc = Allocator::default();
    let parsed = parse_program(&alloc, &source);
    holds_a_bundle_with(&parsed.program, UnpackOptions::default())
}

#[test]
fn the_probe_audit_agrees_over_the_bundle_fixtures() {
    audit_probes_for_tests(true);
    let before = probe_checks_for_tests();
    let files = fixtures();
    assert!(files.len() > 500, "{}", files.len());
    let bundles = files.iter().filter(|path| held(path)).count();
    assert!(bundles > 100, "{bundles}");
    assert!(bundles < files.len(), "{bundles}");
    let checks = probe_checks_for_tests() - before;
    assert!(checks > 100_000, "{checks}");
    audit_probes_for_tests(false);
}
