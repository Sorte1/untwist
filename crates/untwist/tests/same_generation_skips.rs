use std::sync::{Mutex, MutexGuard, PoisonError};

use oxc_allocator::Allocator;
use untwist_core::ast_util::respan::{reset_synthetic_spans, SYNTHETIC_BASE};
use untwist_core::parse::parse_program;
use untwist_core::pass::skip::{auditing, skips_off_for_tests};
use untwist_core::pass::{full_rounds_for_tests, take_work_for_tests, Note, PassOptions};
use untwist_core::print::{print, PrintStyle};
use untwist_core::semantic::build_scoping;
use untwist_deobfuscate::driver::run_deobfuscate;
use untwist_testing::js_files_in;

static SERIAL: Mutex<()> = Mutex::new(());

fn serial() -> MutexGuard<'static, ()> {
    SERIAL.lock().unwrap_or_else(PoisonError::into_inner)
}

const STRIDE: usize = 37;

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Skipping,
    NoSkips,
    FullRounds,
}

#[derive(Debug, PartialEq)]
struct Observed {
    printed: String,
    notes: Vec<Note>,
    per_pass: Vec<(&'static str, u32)>,
    rounds: u32,
}

impl Observed {
    fn placed(self) -> Self {
        let notes = self.notes.into_iter().map(placed).collect();
        Self { notes, ..self }
    }
}

fn placed(note: Note) -> Note {
    let span = note.span.filter(|span| span.start < SYNTHETIC_BASE);
    Note { span, ..note }
}

fn deobfuscated(source: &str, unsafe_transforms: bool) -> Observed {
    reset_synthetic_spans();
    let alloc = Allocator::default();
    let mut parsed = parse_program(&alloc, source);
    let sem = build_scoping(&parsed.program);
    let opts = PassOptions {
        unsafe_transforms,
        ..PassOptions::default()
    };
    let (_, report) = run_deobfuscate(&alloc, &mut parsed.program, sem, &opts);
    Observed {
        printed: print(&parsed.program, PrintStyle::Compact),
        notes: report.notes,
        per_pass: report.per_pass,
        rounds: report.iterations,
    }
}

fn run(source: &str, unsafe_transforms: bool, mode: Mode) -> (Observed, usize) {
    full_rounds_for_tests(mode == Mode::FullRounds);
    skips_off_for_tests(mode == Mode::NoSkips);
    take_work_for_tests();
    let observed = deobfuscated(source, unsafe_transforms);
    let skipped = take_work_for_tests()
        .iter()
        .filter(|traversal| traversal.skipped)
        .count();
    full_rounds_for_tests(false);
    skips_off_for_tests(false);
    (observed, skipped)
}

fn inputs() -> Vec<(String, String)> {
    let mut inputs = js_files_in("fixtures/obfuscated");
    inputs.extend(
        js_files_in("fixtures/obfuscator-io")
            .into_iter()
            .step_by(STRIDE),
    );
    inputs
}

#[test]
fn skipping_unchanged_stages_decodes_and_notes_what_running_them_does() {
    let _serial = serial();
    let mut skipped = 0;
    for unsafe_transforms in [false, true] {
        for (name, source) in inputs() {
            let (fast, skips) = run(&source, unsafe_transforms, Mode::Skipping);
            let (slow, none) = run(&source, unsafe_transforms, Mode::NoSkips);
            assert_eq!(none, 0, "{name}");
            assert_eq!(fast, slow, "{name} (unsafe {unsafe_transforms})");
            let (full, _) = run(&source, unsafe_transforms, Mode::FullRounds);
            assert!(
                fast.placed() == full.placed(),
                "{name} (unsafe {unsafe_transforms})"
            );
            skipped += skips;
        }
    }
    assert!(skipped > 0 || auditing());
}
