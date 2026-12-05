use std::sync::{Mutex, MutexGuard, PoisonError};

use oxc_allocator::Allocator;
use untwist_core::ast_util::respan::{reset_synthetic_spans, SYNTHETIC_BASE};
use untwist_core::parse::parse_program;
use untwist_core::pass::skip::{auditing, skips_off_for_tests};
use untwist_core::pass::{full_rounds_for_tests, take_work_for_tests, Note, PassOptions};
use untwist_core::print::{print, PrintStyle};
use untwist_core::semantic::build_scoping;
use untwist_deobfuscate::decoded::PASS as DECODE_PASS;
use untwist_deobfuscate::driver::run_deobfuscate;
use untwist_eval::stats::DecodeStats;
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
    spend: (DecodeStats, u64),
}

impl Observed {
    fn placed(self) -> Self {
        let notes = self.notes.into_iter().map(placed).collect();
        Self {
            notes,
            spend: Default::default(),
            ..self
        }
    }
}

fn placed(note: Note) -> Note {
    let span = note.span.filter(|span| span.start < SYNTHETIC_BASE);
    Note { span, ..note }
}

fn deobfuscated(source: &str, unsafe_transforms: bool) -> Observed {
    reset_synthetic_spans();
    let _ = untwist_eval::stats::take();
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
        spend: (untwist_eval::stats::take(), report.heap_charged),
    }
}

fn run(source: &str, unsafe_transforms: bool, mode: Mode) -> (Observed, Vec<&'static str>) {
    full_rounds_for_tests(mode == Mode::FullRounds);
    skips_off_for_tests(mode == Mode::NoSkips);
    take_work_for_tests();
    let observed = deobfuscated(source, unsafe_transforms);
    let skipped = take_work_for_tests()
        .iter()
        .filter(|traversal| traversal.skipped)
        .map(|traversal| traversal.first_pass)
        .collect();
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
    let mut skipped = Vec::new();
    for unsafe_transforms in [false, true] {
        for (name, source) in inputs() {
            let (fast, skips) = run(&source, unsafe_transforms, Mode::Skipping);
            let (slow, none) = run(&source, unsafe_transforms, Mode::NoSkips);
            assert!(none.is_empty(), "{name}");
            assert_eq!(fast, slow, "{name} (unsafe {unsafe_transforms})");
            let (full, _) = run(&source, unsafe_transforms, Mode::FullRounds);
            assert!(
                fast.placed() == full.placed(),
                "{name} (unsafe {unsafe_transforms})"
            );
            skipped.extend(skips);
        }
    }
    let decodes = skipped.iter().filter(|pass| **pass == DECODE_PASS).count();
    assert!(decodes > 0 || auditing(), "{skipped:?}");
}

const ROTATED_ARRAY_BEHIND_A_PATCHED_SHIFT: &str = "\
(function () {
function a() { var h = ['log', '3', '1', '2']; a = function () { return h; }; return a(); }
function b(c, d) { var e = a(); return (b = function (f, g) { f = f - 0x0; var i = e[f]; return i; }), b(c, d); }
(function (c, d) {
  var k = b, f = c();
  while (!![]) {
    try {
      var g = parseInt(k(0x0)) * 0x1 + parseInt(k(0x1)) * 0x2 + parseInt(k(0x2)) * 0x3;
      if (g === d) break;
      else f['push'](f['shift']());
    } catch (h) { f['push'](f['shift']()); }
  }
})(a, 0xb);
var P = Array.prototype;
var s = P.shift;
P.shift = function () { return s.call(this); };
function w(x) { return b(x - 0x1); }
console[w(0x4)](w(0x1), w(0x2));
})();
";

#[test]
fn a_skipped_refused_decode_spends_and_reports_what_running_it_does() {
    let _serial = serial();
    let source = ROTATED_ARRAY_BEHIND_A_PATCHED_SHIFT;
    let (fast, _) = run(source, false, Mode::Skipping);
    let (slow, _) = run(source, false, Mode::NoSkips);
    assert_eq!(fast, slow);
}
