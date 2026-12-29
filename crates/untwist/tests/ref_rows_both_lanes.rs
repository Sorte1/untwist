use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::thread;

use sha2::{Digest, Sha256};
use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{node_or_skip, printed};

const DIFFERENCES: &str = include_str!("data/unsafe_lane_differences.txt");
const LANES: &str = include_str!("../../../docs/lanes.md");
const RUN_IN_BOTH_LANES_BY_THEIR_OWN_TEST: [&str; 2] = ["shell_binding_rows", "shared_global_rows"];
const INPUT_BREAK: &str = " @@ ";
const MINIMUM_ROWS: usize = 480;
const WORKERS: usize = 4;
const MARK_BYTES: usize = 4;
const UNMARKED: &str = "prints-the-global-object";

type RowName = (String, String);
type Printed = Result<String, String>;

struct Row {
    name: RowName,
    program: String,
}

enum Record<'t> {
    Premise {
        name: &'t str,
        sentence: &'t str,
    },
    KnownFault {
        name: &'t str,
    },
    Premised {
        premise: &'t str,
        row: RowName,
        mark: &'t str,
    },
    Faulty {
        fault: &'t str,
        row: RowName,
        mark: &'t str,
    },
}

fn row_name(file: &str, label: &str) -> RowName {
    (file.to_string(), label.to_string())
}

fn record(line: &str) -> Record<'_> {
    match line.split('|').collect::<Vec<&str>>().as_slice() {
        ["premise", name, sentence] => Record::Premise { name, sentence },
        ["known-fault", name] => Record::KnownFault { name },
        ["fault", file, label, fault, mark] => Record::Faulty {
            fault,
            row: row_name(file, label),
            mark,
        },
        [premise, file, label, mark] => Record::Premised {
            premise,
            row: row_name(file, label),
            mark,
        },
        _ => panic!("unexpected line {line}"),
    }
}

fn records() -> Vec<Record<'static>> {
    DIFFERENCES
        .lines()
        .filter(|line| !line.is_empty())
        .map(record)
        .collect()
}

fn recorded() -> BTreeMap<RowName, String> {
    records()
        .into_iter()
        .filter_map(|record| match record {
            Record::Premised { row, mark, .. } | Record::Faulty { row, mark, .. } => {
                Some((row, mark.to_string()))
            }
            Record::Premise { .. } | Record::KnownFault { .. } => None,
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
        .filter(|(file, _)| !RUN_IN_BOTH_LANES_BY_THEIR_OWN_TEST.contains(&file.as_str()))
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

fn mark_of(before: &Printed, after: &Printed) -> String {
    Sha256::digest(format!("{before:?}\n{after:?}"))
        .iter()
        .take(MARK_BYTES)
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn wrong_rows(node: &Path, rows: &[&Row]) -> [Vec<(RowName, String)>; 2] {
    let dir = tempfile::tempdir().unwrap();
    let mut wrong = [Vec::new(), Vec::new()];
    for row in rows {
        let before = printed(node, dir.path(), &row.program);
        for (lane, found) in wrong.iter_mut().enumerate() {
            let after = printed(node, dir.path(), &transformed(lane == 1, &row.program));
            if before.is_err() || after != before {
                found.push((row.name.clone(), mark_of(&before, &after)));
            }
        }
    }
    wrong
}

fn wrong_in_each_lane(node: &Path, rows: &[Row]) -> [BTreeMap<RowName, String>; 2] {
    let found: Vec<[Vec<(RowName, String)>; 2]> = thread::scope(|scope| {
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
    let recorded = recorded();
    let new = unsafe_lane
        .iter()
        .filter(|(row, _)| !recorded.contains_key(*row));
    let changed = unsafe_lane.iter().filter(|(row, mark)| {
        recorded
            .get(*row)
            .is_some_and(|known| known != *mark && known != UNMARKED)
    });
    let gone = recorded
        .iter()
        .filter(|(row, _)| !unsafe_lane.contains_key(*row));
    let problems = [
        ("wrong by default", default.iter().collect::<Vec<_>>()),
        ("wrong under --unsafe, not recorded", new.collect()),
        ("recorded, but prints something else now", changed.collect()),
        ("recorded, but right now", gone.collect()),
    ];
    assert!(
        problems.iter().all(|(_, rows)| rows.is_empty()),
        "{problems:#?}"
    );
}

#[test]
fn every_refused_row_is_one_program() {
    let joined: Vec<RowName> = refused_rows()
        .into_iter()
        .filter(|row| row.program.contains(INPUT_BREAK))
        .map(|row| row.name)
        .collect();
    assert!(joined.is_empty(), "{joined:#?}");
}

#[test]
fn every_recorded_difference_names_a_documented_premise_or_a_known_fault() {
    let documented = LANES.split_whitespace().collect::<Vec<_>>().join(" ");
    let records = records();
    let mut premises = BTreeSet::new();
    let mut faults = BTreeSet::new();
    for record in &records {
        match record {
            Record::Premise { name, sentence } => {
                assert!(documented.contains(sentence), "{name}: {sentence}");
                premises.insert(*name);
            }
            Record::KnownFault { name } => {
                faults.insert(*name);
            }
            Record::Premised { .. } | Record::Faulty { .. } => {}
        }
    }
    let mut used = BTreeSet::new();
    for record in &records {
        match record {
            Record::Premised { premise, row, .. } => {
                assert!(premises.contains(premise), "{premise}: {row:?}");
            }
            Record::Faulty { fault, row, .. } => {
                assert!(faults.contains(fault), "{fault}: {row:?}");
                used.insert(*fault);
            }
            Record::Premise { .. } | Record::KnownFault { .. } => {}
        }
    }
    assert_eq!(used, faults, "a known fault without a row");
}
