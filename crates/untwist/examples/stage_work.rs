use std::sync::{Arc, Mutex};

use untwist::{Options, Pipeline, Progress, ProgressSink};

const SETUP: &str = "setup";

#[inline(never)]
#[no_mangle]
pub extern "C" fn untwist_stage_boundary(sequence: u64) -> u64 {
    std::hint::black_box(sequence)
}

struct Ledger {
    sequence: u64,
    current: &'static str,
    closed: Vec<&'static str>,
}

impl Ledger {
    fn close(&mut self, next: &'static str) {
        self.sequence = untwist_stage_boundary(self.sequence + 1);
        self.closed.push(self.current);
        self.current = next;
    }
}

fn stage_of(progress: Progress) -> Option<&'static str> {
    match progress {
        Progress::StageBegins(name) => Some(name),
        _ => None,
    }
}

fn options(lane: &str, ledger: &Arc<Mutex<Ledger>>) -> Options {
    let heard = Arc::clone(ledger);
    let mut options = Options {
        unsafe_transforms: lane == "unsafe",
        jobs: std::num::NonZeroUsize::new(1),
        ..Options::default()
    };
    options.isolation.progress = Some(ProgressSink::new(move |progress| {
        if let Some(stage) = stage_of(progress) {
            heard.lock().expect("the ledger").close(stage);
        }
    }));
    options
}

fn measure(path: &str, lane: &str) {
    let source = std::fs::read_to_string(path).unwrap_or_else(|err| panic!("read {path}: {err}"));
    let ledger = Arc::new(Mutex::new(Ledger {
        sequence: 0,
        current: SETUP,
        closed: Vec::new(),
    }));
    let output = Pipeline::new(options(lane, &ledger)).run(&source);
    assert!(output.panicked.is_empty(), "{path} {lane}: a pass panicked");
    let mut ledger = ledger.lock().expect("the ledger");
    ledger.close(SETUP);
    for stage in &ledger.closed {
        println!("{path}\t{lane}\t{stage}");
    }
}

fn main() {
    for entry in std::env::args().skip(1) {
        let (lane, path) = entry
            .split_once(':')
            .unwrap_or_else(|| panic!("{entry}: want LANE:PATH"));
        measure(path, lane);
    }
}
