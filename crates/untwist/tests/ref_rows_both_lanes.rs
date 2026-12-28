use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::thread;

use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{node_or_skip, printed};

const DIFFERENCES: &str = include_str!("data/unsafe_lane_differences.txt");
const LANES: &str = include_str!("../../../docs/lanes.md");
const RUN_AS_A_CALLED_FUNCTION: &str = "shell_binding_rows";
const MINIMUM_ROWS: usize = 500;
const WORKERS: usize = 4;

type RowName = (String, String);

struct Row {
    name: RowName,
    program: String,
}

fn fields(line: &str) -> Vec<&str> {
    line.splitn(4, '|').collect()
}

fn premises() -> BTreeMap<&'static str, &'static str> {
    DIFFERENCES
        .lines()
        .filter_map(|line| line.strip_prefix("premise|")?.split_once('|'))
        .collect()
}

fn recorded() -> BTreeSet<RowName> {
    DIFFERENCES
        .lines()
        .filter(|line| !line.is_empty() && !line.starts_with("premise|"))
        .map(|line| match fields(line).as_slice() {
            [_, file, label, ..] => (file.to_string(), label.to_string()),
            _ => panic!("unexpected line {line}"),
        })
        .collect()
}

fn data_files() -> Vec<PathBuf> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data");
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "txt"))
        .collect();
    files.sort();
    files
}

fn refused_rows() -> Vec<Row> {
    data_files()
        .into_iter()
        .map(|path| {
            let file = path.file_stem().unwrap().to_string_lossy().into_owned();
            (file, std::fs::read_to_string(&path).unwrap())
        })
        .filter(|(file, _)| file != RUN_AS_A_CALLED_FUNCTION)
        .flat_map(|(file, text)| {
            text.lines()
                .filter(|line| line.starts_with("ref-"))
                .filter_map(|line| line.split_once('|'))
                .map(|(label, program)| Row {
                    name: (file.clone(), label.to_string()),
                    program: program.to_string(),
                })
                .collect::<Vec<Row>>()
        })
        .collect()
}

fn transformed(unsafe_transforms: bool, source: &str) -> String {
    let options = Options {
        unsafe_transforms,
        unpack: false,
        jsx: false,
        ..Options::default()
    };
    Pipeline::new(options).run(source).code().to_string()
}

fn wrong_rows(node: &Path, rows: &[&Row]) -> [Vec<RowName>; 2] {
    let dir = tempfile::tempdir().unwrap();
    let mut wrong = [Vec::new(), Vec::new()];
    for row in rows {
        let before = printed(node, dir.path(), &row.program);
        for (lane, found) in wrong.iter_mut().enumerate() {
            let after = printed(node, dir.path(), &transformed(lane == 1, &row.program));
            if before.is_err() || after != before {
                found.push(row.name.clone());
            }
        }
    }
    wrong
}

fn wrong_in_each_lane(node: &Path, rows: &[Row]) -> [BTreeSet<RowName>; 2] {
    let found: Vec<[Vec<RowName>; 2]> = thread::scope(|scope| {
        let workers: Vec<_> = (0..WORKERS)
            .map(|worker| {
                let share: Vec<&Row> = rows.iter().skip(worker).step_by(WORKERS).collect();
                scope.spawn(move || wrong_rows(node, &share))
            })
            .collect();
        workers
            .into_iter()
            .map(|worker| worker.join().unwrap())
            .collect()
    });
    let lane = |index: usize| {
        found
            .iter()
            .flat_map(|wrong| wrong[index].clone())
            .collect()
    };
    [lane(0), lane(1)]
}

#[test]
fn every_refused_row_runs_like_node_in_both_lanes_but_for_the_recorded_differences() {
    let Some(node) = node_or_skip() else {
        return;
    };
    let rows = refused_rows();
    assert!(rows.len() >= MINIMUM_ROWS, "found {} rows", rows.len());
    let [default, unsafe_lane] = wrong_in_each_lane(&node, &rows);
    assert!(default.is_empty(), "wrong by default: {default:#?}");
    let recorded = recorded();
    let new: Vec<&RowName> = unsafe_lane.difference(&recorded).collect();
    let gone: Vec<&RowName> = recorded.difference(&unsafe_lane).collect();
    assert!(
        new.is_empty(),
        "wrong under --unsafe, not recorded: {new:#?}"
    );
    assert!(gone.is_empty(), "recorded, but right now: {gone:#?}");
}

#[test]
fn every_recorded_difference_names_a_documented_premise_or_a_fault() {
    let documented = LANES.split_whitespace().collect::<Vec<_>>().join(" ");
    let premises = premises();
    for (name, sentence) in &premises {
        assert!(documented.contains(sentence), "{name}: {sentence}");
    }
    for line in DIFFERENCES.lines().filter(|line| !line.is_empty()) {
        let known = match fields(line).as_slice() {
            ["premise", ..] => true,
            ["fault", _, _, cause] => !cause.is_empty(),
            [premise, _, _] => premises.contains_key(premise),
            _ => false,
        };
        assert!(known, "{line}");
    }
}
