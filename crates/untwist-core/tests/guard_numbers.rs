use oxc_allocator::Allocator;
use oxc_ast::ast::NumericLiteral;
use oxc_ast_visit::VisitJsMut;
use untwist_core::parse::parse_program;
use untwist_core::print::{pretty_codegen, print, PrintStyle};
use untwist_core::reflow::{print_placing, reflow_recorded, GuardTally};

const GUARD: &str = "var guard = function () {
  var first = true;
  return function (c, fn) {
    var r = first ? function () {var q = VALUE;if (fn) {var x = fn.apply(c, arguments);fn = null;return x;}} : function () {};
    first = false;
    return r;
  };
}();
";

const MARKED: f64 = 777.0;

struct Numbers(f64);

impl<'a> VisitJsMut<'a> for Numbers {
    fn visit_numeric_literal(&mut self, it: &mut NumericLiteral<'a>) {
        if it.value == MARKED {
            it.value = self.0;
            it.raw = None;
        }
    }
}

fn compacted(source: &str, number: f64) -> (bool, String) {
    let alloc = Allocator::default();
    let mut parsed = parse_program(&alloc, source);
    assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
    Numbers(number).visit_program(&mut parsed.program);
    let today = print(&parsed.program, PrintStyle::Pretty);
    let expected = reflow_recorded(pretty_codegen(&parsed.program));
    let printed = print_placing(&alloc, &mut parsed.program, None);
    let placed = printed.is_placed();
    let (code, record, _) = printed.finish(None);
    assert_eq!((&code, &record), (&expected.0, &expected.1), "{source}");
    assert_eq!(code, today);
    let one = GuardTally {
        compacted: 1,
        kept: 0,
    };
    assert_eq!(record.tally(), one, "{code}");
    (placed, code)
}

fn guard(value: &str) -> String {
    GUARD.replace("VALUE", value)
}

#[test]
fn a_guard_that_holds_an_infinite_number_is_printed_on_one_line() {
    let values = [
        ("1e999", "Infinity"),
        ("-1e999", "-Infinity"),
        ("2 * 1e999", "2 * Infinity"),
        ("[1e999]", "[Infinity]"),
        ("{ 1e999: 1 }", "{ Infinity: 1 }"),
        ("{ [1e999]: 1 }", "{ [Infinity]: 1 }"),
        ("(1e999).a", "Infinity.a"),
    ];
    for (value, printed) in values {
        let (placed, code) = compacted(&guard(value), MARKED);
        assert_eq!(placed, !value.starts_with("{ 1e999"), "{value}");
        assert_eq!(code.trim_end(), guard(printed).trim_end());
    }
}

#[test]
fn a_guard_that_holds_a_number_a_pass_computed_is_printed_on_one_line() {
    let numbers = [
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NAN,
        -0.0,
        -5.0,
        -0.5,
        1e21,
        5e-324,
        f64::MAX,
    ];
    let places = [
        "777", "-777", "777 .a", "a - 777", "777 ** 2", "a[777]", "+777",
    ];
    for number in numbers {
        for place in places {
            compacted(&guard(place), number);
        }
    }
}

#[test]
fn a_shadowed_infinity_is_still_spelled_as_a_division() {
    let (placed, code) = compacted(&format!("var Infinity = 1;\n{}", guard("1e999")), MARKED);
    assert!(!placed);
    assert!(code.contains("function () {var q = 1 / 0;if (fn)"));
}

#[test]
fn control_a_guard_with_a_line_break_in_a_template_keeps_its_lines() {
    for value in ["`a\nb`", "[1e999, `a\nb`]"] {
        let alloc = Allocator::default();
        let source = guard(value);
        let mut parsed = parse_program(&alloc, &source);
        let today = print(&parsed.program, PrintStyle::Pretty);
        let (code, record, _) = print_placing(&alloc, &mut parsed.program, None).finish(None);
        assert_eq!(code, today);
        assert!(code.contains("a\nb"));
        let kept = GuardTally {
            compacted: 0,
            kept: 1,
        };
        assert_eq!(record.tally(), kept);
    }
}
