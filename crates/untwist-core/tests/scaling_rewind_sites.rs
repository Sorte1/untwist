#[allow(dead_code)]
#[path = "../../untwist-testing/src/work.rs"]
mod work;

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::hint::black_box;
use std::time::Duration;

use oxc_allocator::Allocator;
use untwist_core::parse::parse_program;
use work::{fewest, Work};

const RUNS: usize = 5;
const SMALL: usize = 4_000;
const LARGE: usize = 2 * SMALL;
const RATIO_BOUND: f64 = 3.0;
const MEMORY_RATIO_BOUND: f64 = 3.0;
const FLOOR: Duration = Duration::from_micros(100);
const STACK_BYTES: usize = 1 << 30;
const REPEAT_STEP: usize = 1_000;
const SQUARE_SHARE: usize = 100;

thread_local! {
    static REQUESTED: Cell<usize> = const { Cell::new(0) };
}

struct Requested;

fn request(bytes: usize) {
    let _ = REQUESTED.try_with(|total| total.set(total.get().saturating_add(bytes)));
}

unsafe impl GlobalAlloc for Requested {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        request(layout.size());
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, block: *mut u8, layout: Layout) {
        unsafe { System.dealloc(block, layout) }
    }

    unsafe fn realloc(&self, block: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        request(new_size.saturating_sub(layout.size()));
        unsafe { System.realloc(block, layout, new_size) }
    }
}

#[global_allocator]
static ALLOCATOR: Requested = Requested;

fn jsx_type_parameters(n: usize) -> String {
    format!("x={}1{};", "<T extends U>{".repeat(n), "}</T>".repeat(n))
}

fn generic_arrows(n: usize) -> String {
    format!("x={}1;", "<T extends U>(a)=>".repeat(n))
}

fn conflict_markers(n: usize) -> String {
    format!("<<<<<<< a\n{}=======\n>>>>>>> b\n", "x;\n".repeat(n))
}

fn on_a_deep_stack<T: Send>(body: impl FnOnce() -> T + Send) -> T {
    std::thread::scope(|scope| {
        std::thread::Builder::new()
            .stack_size(STACK_BYTES)
            .spawn_scoped(scope, body)
            .expect("a thread with a deep stack")
            .join()
            .expect("the parse finishes")
    })
}

fn parse_work(source: &str, repeats: usize) -> Work {
    on_a_deep_stack(|| {
        let mut arena = Allocator::default();
        fewest(RUNS, || {
            for _ in 0..repeats {
                arena.reset();
                parse_program(&arena, source);
            }
        })
    })
}

fn requested_by(body: impl FnOnce() + Send) -> usize {
    on_a_deep_stack(|| {
        let before = REQUESTED.get();
        body();
        REQUESTED.get() - before
    })
}

fn parse_memory(source: &str, repeats: usize) -> usize {
    requested_by(|| {
        let arena = Allocator::default();
        for _ in 0..repeats {
            parse_program(&arena, source);
        }
    })
}

fn parse_memory_and_heap(source: &str, heap_bytes: usize) -> usize {
    requested_by(|| {
        parse_program(&Allocator::default(), source);
        black_box(Vec::<u8>::with_capacity(heap_bytes));
    })
}

fn growth(site: &str, work_at: impl Fn(usize) -> Work) -> f64 {
    let (small, large) = (work_at(SMALL), work_at(LARGE));
    let ratio = large.ratio_to(small.at_least(FLOOR));
    println!("{site}: {small} -> {large} ({ratio:.2}x)");
    ratio
}

fn memory_growth(site: &str, bytes_at: impl Fn(usize) -> usize) -> f64 {
    let (small, large) = (bytes_at(SMALL), bytes_at(LARGE));
    let ratio = large as f64 / small.max(1) as f64;
    println!("{site}: {small} -> {large} bytes requested ({ratio:.2}x)");
    ratio
}

fn assert_linear(site: &str, make: fn(usize) -> String) {
    let ratio = growth(site, |n| parse_work(&make(n), 1));
    assert!(
        ratio <= RATIO_BOUND,
        "{site}: x{ratio:.2} work for twice the input, the bound is x{RATIO_BOUND}"
    );
    let ratio = memory_growth(site, |n| parse_memory(&make(n), 1));
    assert!(
        ratio <= MEMORY_RATIO_BOUND,
        "{site}: x{ratio:.2} memory for twice the input, the bound is x{MEMORY_RATIO_BOUND}"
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

#[test]
fn the_memory_bound_refuses_a_quadratic_arena() {
    let ratio = memory_growth("quadratic arena", |n| {
        parse_memory(&jsx_type_parameters(n), n / REPEAT_STEP)
    });
    assert!(ratio > MEMORY_RATIO_BOUND, "it grew only x{ratio:.2}");
}

#[test]
fn the_memory_bound_refuses_a_quadratic_heap() {
    for make in [generic_arrows, conflict_markers] {
        let ratio = memory_growth("quadratic heap", |n| {
            parse_memory_and_heap(&make(n), n * n / SQUARE_SHARE)
        });
        assert!(ratio > MEMORY_RATIO_BOUND, "it grew only x{ratio:.2}");
    }
}
