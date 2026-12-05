use oxc_allocator::Allocator;
use untwist_core::parse::parse_program;
use untwist_eval::budget::Budget;
use untwist_eval::interp::eval_script_in;
use untwist_eval::test_hooks::{record_units_charged, UnitRecord};

const HEAP_SPENT: &str = "the input's heap budget is spent";

fn run(source: &str) -> (UnitRecord, String) {
    let alloc = Allocator::default();
    let parsed = parse_program(&alloc, source);
    assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
    let mut value = String::new();
    let records = record_units_charged(|| {
        eval_script_in(&parsed.program, Budget::new(1 << 30), |result, _| {
            value = format!("{:?}", result.ok());
        })
    });
    (records.into_iter().next().expect("a record"), value)
}

#[test]
fn a_regex_whose_backtracking_outgrows_the_heap_budget_bails_on_the_budget() {
    let source = "var s = 'x'; for (var i = 0; i < 20; i++) s += s; /(x+)/.test(s);";
    let (record, value) = run(source);
    assert_eq!(record.bail.as_deref(), Some(HEAP_SPENT), "{value}");
    assert!(record.heap_peak > 0);
}

#[test]
fn a_regex_whose_backtracking_fits_the_heap_budget_is_charged_and_matches() {
    let source = "var s = 'x'; for (var i = 0; i < 12; i++) s += s; /(x+)/.test(s);";
    let (record, value) = run(source);
    assert_eq!(record.bail, None, "{value}");
    assert!(value.contains("true"), "{value}");
    assert!(record.heap_peak > 4096 * 2 * 2, "{record:?}");
}
