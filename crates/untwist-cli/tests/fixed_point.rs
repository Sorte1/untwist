mod common;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use common::bin;

const CORPORA: [&str; 4] = [
    "fixtures/behaviour",
    "fixtures/reference/deobfuscate",
    "fixtures/reference/unpack",
    "fixtures/unminify",
];
const LANES: [&str; 2] = ["safe", "unsafe"];
const RENAMES: [&str; 3] = ["none", "mangle", "smart"];
const ALLOWLIST: &str = "tests/fixed-point-allowlist.txt";
const WORKERS: usize = 4;

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Debug)]
struct Case {
    lane: String,
    rename: String,
    path: String,
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("repository root")
}

fn is_script(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension == "js" || extension == "mjs")
}

fn inputs() -> Vec<String> {
    let root = repo_root();
    let mut files: Vec<String> = CORPORA
        .iter()
        .flat_map(|corpus| {
            std::fs::read_dir(root.join(corpus))
                .unwrap_or_else(|error| panic!("read {corpus}: {error}"))
                .filter_map(|entry| entry.ok().map(|entry| entry.path()))
                .filter(|path| is_script(path))
                .map(|path| format!("{corpus}/{}", path.file_name().unwrap().to_string_lossy()))
                .collect::<Vec<_>>()
        })
        .collect();
    files.sort();
    files
}

fn cases() -> Vec<Case> {
    let mut cases = Vec::new();
    for path in inputs() {
        for lane in LANES {
            for rename in RENAMES {
                cases.push(Case {
                    lane: lane.to_string(),
                    rename: rename.to_string(),
                    path: path.clone(),
                });
            }
        }
    }
    cases
}

fn parse_allowlist_line(line: &str) -> Case {
    let mut words = line.split_whitespace();
    let mut next = || words.next().unwrap_or_default().to_string();
    let case = Case {
        lane: next(),
        rename: next(),
        path: next(),
    };
    assert!(
        LANES.contains(&case.lane.as_str())
            && RENAMES.contains(&case.rename.as_str())
            && !case.path.is_empty()
            && line.contains(" # "),
        "malformed {ALLOWLIST} line (want `<lane> <rename> <path> # <cause>`): {line}"
    );
    case
}

fn allowlist() -> Vec<Case> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(ALLOWLIST);
    std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("read {}: {error}", path.display()))
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(parse_allowlist_line)
        .collect()
}

fn run(case: &Case, input: &Path) -> Option<String> {
    let mut command = bin();
    if case.lane == "unsafe" {
        command.arg("--unsafe");
    }
    if case.rename != "none" {
        command.arg("--rename").arg(&case.rename);
    }
    let out = command.arg(input).output().expect("spawn untwist");
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

fn intermediate(dir: &Path, index: usize, case: &Case) -> PathBuf {
    let name = Path::new(&case.path).file_name().expect("file name");
    dir.join(format!("{index}-{}", name.to_string_lossy()))
}

fn is_fixed_point(case: &Case, dir: &Path, index: usize) -> bool {
    let Some(once) = run(case, &repo_root().join(&case.path)) else {
        return true;
    };
    let rerun = intermediate(dir, index, case);
    std::fs::write(&rerun, &once).expect("write intermediate");
    let twice = run(case, &rerun);
    std::fs::remove_file(&rerun).ok();
    twice.is_some_and(|twice| twice == once)
}

fn moving_cases(cases: &[Case]) -> Vec<Case> {
    let dir = tempfile::tempdir().expect("tempdir");
    let next = AtomicUsize::new(0);
    let moving = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..WORKERS {
            scope.spawn(|| loop {
                let index = next.fetch_add(1, Ordering::Relaxed);
                let Some(case) = cases.get(index) else {
                    return;
                };
                if !is_fixed_point(case, dir.path(), index) {
                    moving.lock().expect("lock").push(case.clone());
                }
            });
        }
    });
    let mut moving = moving.into_inner().expect("lock");
    moving.sort();
    moving
}

fn describe(cases: &[Case]) -> String {
    cases
        .iter()
        .map(|case| format!("  {} {} {}", case.lane, case.rename, case.path))
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
#[cfg_attr(
    debug_assertions,
    ignore = "about 4,000 CLI runs; run with cargo test --release -p untwist-cli --test fixed_point"
)]
fn a_second_run_over_the_fixture_corpora_changes_nothing() {
    let listed = allowlist();
    let moving = moving_cases(&cases());
    let unlisted: Vec<Case> = moving
        .iter()
        .filter(|case| !listed.contains(case))
        .cloned()
        .collect();
    let stale: Vec<Case> = listed
        .iter()
        .filter(|case| !moving.contains(case))
        .cloned()
        .collect();
    assert!(
        unlisted.is_empty(),
        "a second run changed these outputs and {ALLOWLIST} does not name them:\n{}",
        describe(&unlisted)
    );
    assert!(
        stale.is_empty(),
        "{ALLOWLIST} names outputs that are fixed points now; drop them:\n{}",
        describe(&stale)
    );
}
