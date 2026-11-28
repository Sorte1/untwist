use std::path::{Path, PathBuf};

use untwist::{Options, Pipeline};
use untwist_testing::node::{run, Observed};
use untwist_testing::node_rows::{mismatches, node_or_skip, Mode};

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/r18-shapes")
}

fn sorted(dir: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(dir)
        .expect("fixtures")
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .collect();
    found.sort();
    found
}

fn lane(unsafe_transforms: bool) -> Options {
    Options {
        unsafe_transforms,
        ..Options::default()
    }
}

fn single(unsafe_transforms: bool) -> impl Fn(&str) -> String {
    move |source| {
        Pipeline::new(Options {
            unpack: false,
            ..lane(unsafe_transforms)
        })
        .run(source)
        .code()
        .to_string()
    }
}

#[test]
fn every_shp1_repro_prints_the_same_in_both_lanes() {
    let Some(node) = node_or_skip() else {
        return;
    };
    let programs: Vec<(String, String)> = sorted(&fixtures().join("shp1"))
        .into_iter()
        .map(|path| {
            let name = path.file_name().unwrap().to_string_lossy().to_string();
            (name, std::fs::read_to_string(&path).expect("repro"))
        })
        .collect();
    assert_eq!(programs.len(), 13);
    let safe = single(false);
    let unsafe_lane = single(true);
    let modes: [Mode<'_>; 2] = [("default", &safe), ("unsafe", &unsafe_lane)];
    let wrong = mismatches(&node, &programs, &modes);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_global_or_with_object_keeps_its_two_reads() {
    for unsafe_transforms in [false, true] {
        let code = single(unsafe_transforms);
        let global = code(
            "Object.defineProperty(this, \"g\", { get() { return {p: 2}; } });\ng.p = g.p ** 3;\n",
        );
        assert!(global.contains("g.p = g.p ** 3"), "{global}");
        let local = code("function f(o) { o.p = o.p ** 3; return o; }\nconsole.log(f({p: 2}));\n");
        assert!(local.contains("o.p **= 3"), "{local}");
    }
}

fn printed(node: &Path, file: &Path) -> String {
    let observed: Observed = run(node, file).expect("spawn").expect("terminates");
    let error = observed
        .stderr
        .lines()
        .find(|line| {
            line.split_once(": ")
                .is_some_and(|(name, _)| name.ends_with("Error") && !name.contains(' '))
        })
        .unwrap_or_default();
    format!("{}{error}\nexit {:?}", observed.stdout, observed.exit)
}

struct Inputs {
    names: Vec<String>,
    sources: Vec<String>,
}

fn inputs(dir: &Path) -> Inputs {
    let mut files: Vec<PathBuf> = sorted(dir)
        .into_iter()
        .filter(|path| path.extension().is_some_and(|ext| ext == "js"))
        .collect();
    files.sort_by_key(|path| path.file_name().is_none_or(|name| name != "index.js"));
    Inputs {
        names: files
            .iter()
            .map(|path| path.file_name().unwrap().to_string_lossy().to_string())
            .collect(),
        sources: files
            .iter()
            .map(|path| std::fs::read_to_string(path).expect("input"))
            .collect(),
    }
}

fn written(inputs: &Inputs, unsafe_transforms: bool, dir: &Path) -> (PathBuf, bool) {
    let sources: Vec<&str> = inputs.sources.iter().map(String::as_str).collect();
    let options = Options {
        input_names: inputs.names.clone(),
        ..lane(unsafe_transforms)
    };
    let out = Pipeline::new(options).run_many(&sources);
    if out.bundle.is_some() {
        out.write_to(dir).expect("write");
        return (dir.join("index.js"), true);
    }
    assert_eq!(out.codes.len(), inputs.names.len());
    for (name, code) in inputs.names.iter().zip(&out.codes) {
        std::fs::write(dir.join(name), code).expect("write");
    }
    (dir.join("index.js"), false)
}

const SPLIT: [&str; 2] = ["z00-ctl-key-inject-2.16", "z00-ctl-key-inject-2.9"];

#[test]
fn every_shp2_bundle_prints_the_same_in_both_lanes() {
    let Some(node) = node_or_skip() else {
        return;
    };
    let mut wrong = Vec::new();
    let mut rows = 0;
    for dir in sorted(&fixtures().join("shp2")) {
        let name = dir.file_name().unwrap().to_string_lossy().to_string();
        let expected = printed(&node, &dir.join("index.js"));
        let inputs = inputs(&dir);
        for unsafe_transforms in [false, true] {
            let out = tempfile::tempdir().expect("temp dir");
            let (entry, split) = written(&inputs, unsafe_transforms, out.path());
            let got = printed(&node, &entry);
            rows += 1;
            if got != expected {
                wrong.push(format!(
                    "{name} (unsafe {unsafe_transforms}): node printed {expected:?}, untwist's output printed {got:?}"
                ));
            }
            if unsafe_transforms && SPLIT.contains(&name.as_str()) && !split {
                wrong.push(format!("{name}: expected a written tree"));
            }
        }
    }
    assert_eq!(rows, 50);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
