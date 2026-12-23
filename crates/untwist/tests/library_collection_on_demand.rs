use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use untwist::libraries::{self, Collection, Shard, ShardSource, INDEX};
use untwist::{Options, Pipeline};

const INPUT: &str = "inputs/eventemitter3.rollup-cjs.terser.js";

static SERIAL: Mutex<()> = Mutex::new(());

#[derive(Clone, Debug, PartialEq, Eq)]
enum Asked {
    Prepare(Vec<String>),
    Read(String),
}

type Log = Arc<Mutex<Vec<Asked>>>;

struct Page {
    log: Log,
    delivers: bool,
}

impl Page {
    fn note(&self, asked: Asked) {
        self.log.lock().expect("the log").push(asked);
    }
}

impl ShardSource for Page {
    fn read(&self, shard: &Shard) -> Result<Vec<u8>, String> {
        self.note(Asked::Read(shard.sha256.clone()));
        match self.delivers {
            true => std::fs::read(fixture().join(&shard.file)).map_err(|error| error.to_string()),
            false => Err("no answer".to_string()),
        }
    }

    fn prepare(&self, shards: &[&Shard]) {
        let hashes = shards.iter().map(|shard| shard.sha256.clone()).collect();
        self.note(Asked::Prepare(hashes));
    }
}

fn serial() -> MutexGuard<'static, ()> {
    SERIAL
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/library-collection")
}

fn attach(delivers: bool) -> Log {
    let index = std::fs::read_to_string(fixture().join(INDEX)).expect("the index");
    let mut collection = Collection::parse(&index).expect("the index parses");
    let filters = collection.filters().expect("filters").clone();
    collection
        .attach_filters(&std::fs::read(fixture().join(&filters.file)).expect("the filters"))
        .expect("the filters load");
    let log = Log::default();
    let page = Page {
        log: Arc::clone(&log),
        delivers,
    };
    libraries::use_builtin(true);
    libraries::attach(collection, Some(Box::new(page)));
    log
}

fn run(source: &str) -> (String, Vec<String>) {
    let output = Pipeline::new(Options {
        unsafe_transforms: true,
        ..Options::default()
    })
    .run(source);
    let names = output
        .libraries()
        .into_iter()
        .map(|summary| summary.library)
        .collect();
    (output.code().to_string(), names)
}

fn input() -> String {
    std::fs::read_to_string(fixture().join(INPUT)).expect("the fixture input")
}

fn asked(log: &Log) -> Vec<Asked> {
    log.lock().expect("the log").clone()
}

#[test]
fn every_wanted_shard_is_announced_before_the_first_one_is_read() {
    let _serial = serial();
    let log = attach(true);
    let (_, names) = run(&input());
    assert!(names.contains(&"eventemitter3".to_string()), "{names:?}");
    let asked = asked(&log);
    let Some(Asked::Prepare(announced)) = asked.first() else {
        panic!("{asked:?}");
    };
    let reads: Vec<&String> = asked
        .iter()
        .filter_map(|entry| match entry {
            Asked::Read(hash) => Some(hash),
            Asked::Prepare(_) => None,
        })
        .collect();
    assert!(
        announced.iter().all(|hash| reads.contains(&hash)),
        "{asked:?}"
    );
}

#[test]
fn a_run_goes_on_without_the_shards_that_do_not_arrive_and_asks_once() {
    let _serial = serial();
    libraries::use_builtin(true);
    let without = run(&input());
    let log = attach(false);
    let with = run(&input());
    assert_eq!(with, without);
    let status = libraries::collection_status().expect("a collection is attached");
    assert!(!status.failures.is_empty());
    assert!(status.shards_loaded.is_empty(), "{status:?}");
    let first = asked(&log);
    assert!(!first.is_empty());
    run(&input());
    assert_eq!(asked(&log), first);
}
