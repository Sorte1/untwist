use untwist_core::parse::parse_program;
use untwist_core::pass::rounds::{answered_rounds_for_tests, audit_rounds_for_tests};
use untwist_core::pass::{run_to_fixpoint, Note, PassCtor, PassGroup, PassOptions};
use untwist_core::print::{print, PrintStyle};
use untwist_core::semantic::build_scoping;
use untwist_testing::{transform_report, Allocator};
use untwist_unminify::notes::UNTRANSPILE_HELPER_UNTRUSTED;
use untwist_unminify::{transpile_ctors, unminify_ctors, untranspile_ctors};

const HELPERS: &str = "function _arrayLikeToArray(r, a) { (null == a || a > r.length) && (a = r.length); for (var e = 0, n = Array(a); e < a; e++) n[e] = r[e]; return n; }
function _arrayWithoutHoles(r) { if (Array.isArray(r)) return _arrayLikeToArray(r); }
function _iterableToArray(r) { if (\"undefined\" != typeof Symbol && null != r[Symbol.iterator] || null != r[\"@@iterator\"]) return Array.from(r); }
function _nonIterableSpread() { throw new TypeError(\"Invalid attempt to spread non-iterable instance.\\nIn order to be iterable, non-array objects must have a [Symbol.iterator]() method.\"); }
function _unsupportedIterableToArray(r, a) { if (r) { if (\"string\" == typeof r) return _arrayLikeToArray(r, a); var t = {}.toString.call(r).slice(8, -1); return \"Object\" === t && r.constructor && (t = r.constructor.name), \"Map\" === t || \"Set\" === t ? Array.from(r) : \"Arguments\" === t || /^(?:Ui|I)nt(?:8|16|32)(?:Clamped)?Array$/.test(t) ? _arrayLikeToArray(r, a) : void 0; } }
function _toConsumableArray(r) { return _arrayWithoutHoles(r) || _iterableToArray(r) || _unsupportedIterableToArray(r) || _nonIterableSpread(); }
";

fn ctors<'a>() -> Vec<PassCtor<'a>> {
    let mut ctors = transpile_ctors();
    ctors.extend(unminify_ctors());
    ctors.extend(untranspile_ctors());
    ctors
}

fn run(source: &str, unsafe_transforms: bool) -> (String, Vec<Note>, u32) {
    let alloc = Allocator::default();
    let opts = PassOptions {
        unsafe_transforms,
        ..PassOptions::default()
    };
    let (code, report) = transform_report(&alloc, source, &ctors(), opts);
    (code, report.notes, report.iterations)
}

fn untrusted(notes: &[Note]) -> bool {
    notes
        .iter()
        .any(|note| note.message == UNTRANSPILE_HELPER_UNTRUSTED)
}

#[test]
fn a_quiet_traversal_that_waits_only_for_trust_is_answered_and_the_audit_agrees() {
    audit_rounds_for_tests(true);
    let source = format!(
        "{HELPERS}window[key] = 0;\nfunction run(a, b) {{ return _toConsumableArray([a, b]); }}\n"
    );
    let (settled, _, _) = run(&source, false);
    let before = answered_rounds_for_tests();
    let (again, notes, iterations) = run(&settled, false);
    assert_eq!(again, settled);
    assert!(answered_rounds_for_tests() > before);
    assert!(untrusted(&notes), "{notes:#?}");
    assert_eq!(iterations, 2);
}

fn second_program_after(first: &str, second: &str, audit: bool) -> (String, Vec<Note>, u32) {
    audit_rounds_for_tests(audit);
    let alloc = Allocator::default();
    let ctors = ctors();
    let mut group = PassGroup::from_ctors(&ctors, PassOptions::default());
    let mut runs = [first, second].map(|source| {
        let mut parsed = parse_program(&alloc, source);
        let scoping = build_scoping(&parsed.program);
        let (_, report) = run_to_fixpoint(&alloc, &mut parsed.program, scoping, &mut group);
        let code = print(&parsed.program, PrintStyle::Pretty);
        (code, report.notes, report.iterations)
    });
    std::mem::take(&mut runs[1])
}

#[test]
fn an_answered_round_leaves_the_pass_as_a_real_repeat_would() {
    let untrusted_source = format!(
        "{HELPERS}window[key] = 0;\nfunction run(a, b) {{ return _toConsumableArray([a, b]); }}\n"
    );
    let (settled, _, _) = run(&untrusted_source, false);
    let trusted_source =
        format!("{HELPERS}function run(a, b) {{ return _toConsumableArray([a, b]); }}\n");
    let before = answered_rounds_for_tests();
    let answered = second_program_after(&settled, &trusted_source, false);
    assert!(answered_rounds_for_tests() > before);
    let repeated = second_program_after(&settled, &trusted_source, true);
    assert_eq!(answered, repeated);
}
