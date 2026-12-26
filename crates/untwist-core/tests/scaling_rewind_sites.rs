#[allow(dead_code)]
#[path = "../../untwist-testing/src/work.rs"]
mod work;

use std::time::Duration;

use oxc_allocator::Allocator;
use untwist_core::parse::parse_program;
use work::{fewest, Work};

const RUNS: usize = 5;
const SMALL: usize = 4_000;
const LARGE: usize = 2 * SMALL;
const RATIO_BOUND: f64 = 3.0;
const FLOOR: Duration = Duration::from_micros(100);
const STACK_BYTES: usize = 1 << 30;
const REPEAT_STEP: usize = 1_000;

fn jsx_type_parameters(n: usize) -> String {
    format!("x={}1{};", "<T extends U>{".repeat(n), "}</T>".repeat(n))
}

fn generic_arrows(n: usize) -> String {
    format!("x={}1;", "<T extends U>(a)=>".repeat(n))
}

fn conflict_markers(n: usize) -> String {
    format!("<<<<<<< a\n{}=======\n>>>>>>> b\n", "x;\n".repeat(n))
}

fn parse_work(source: &str, repeats: usize) -> Work {
    std::thread::scope(|scope| {
        std::thread::Builder::new()
            .stack_size(STACK_BYTES)
            .spawn_scoped(scope, || {
                let mut arena = Allocator::default();
                fewest(RUNS, || {
                    for _ in 0..repeats {
                        arena.reset();
                        parse_program(&arena, source);
                    }
                })
            })
            .expect("a thread with a deep stack")
            .join()
            .expect("the parse finishes")
    })
}

fn growth(site: &str, work_at: impl Fn(usize) -> Work) -> f64 {
    let (small, large) = (work_at(SMALL), work_at(LARGE));
    let ratio = large.ratio_to(small.at_least(FLOOR));
    println!("{site}: {small} -> {large} ({ratio:.2}x)");
    ratio
}

fn assert_linear(site: &str, make: fn(usize) -> String) {
    let ratio = growth(site, |n| parse_work(&make(n), 1));
    assert!(
        ratio <= RATIO_BOUND,
        "{site}: x{ratio:.2} work for twice the input, the bound is x{RATIO_BOUND}"
    );
}

#[test]
fn rewinding_jsx_type_parameters_scales_linearly() {
    assert_linear("jsx type parameters", jsx_type_parameters);
}

#[test]
fn rewinding_generic_arrows_scales_linearly() {
    assert_linear("generic arrows", generic_arrows);
}

#[test]
fn rewinding_conflict_markers_scales_linearly() {
    assert_linear("conflict markers", conflict_markers);
}

#[test]
fn the_bound_refuses_quadratic_work() {
    for make in [jsx_type_parameters, generic_arrows, conflict_markers] {
        let ratio = growth("quadratic", |n| parse_work(&make(n), n / REPEAT_STEP));
        assert!(ratio > RATIO_BOUND, "quadratic work grew only x{ratio:.2}");
    }
}
