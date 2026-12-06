use std::time::Duration;

use untwist::{Options, Pipeline};
use untwist_testing::work::{fewest, Work};

const RUNS: usize = 3;
const FACTOR: usize = 4;
const RATIO_BOUND: f64 = 8.0;
const FLOOR: Duration = Duration::from_millis(1);

pub fn fastest_run(source: &str, options: fn() -> Options) -> Work {
    fewest(RUNS, || {
        Pipeline::new(options()).run(source);
    })
}

pub fn assert_scales_linearly(
    shape: &str,
    small: usize,
    make: impl Fn(usize) -> String,
    options: fn() -> Options,
) {
    let small_cost = fastest_run(&make(small), options).at_least(FLOOR);
    let large = small * FACTOR;
    let large_cost = fastest_run(&make(large), options);
    let ratio = large_cost.ratio_to(small_cost);
    assert!(
        ratio < RATIO_BOUND,
        "{shape}: {large} copies took {large_cost}, {small} took {small_cost}: \
         x{ratio:.1} for x{FACTOR} the input, the bound is x{RATIO_BOUND}"
    );
}
