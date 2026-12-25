use std::hint::black_box;

use untwist_testing::work::{fewest, spent, unit, Unit, Work};

fn linear(count: u64) {
    let mut total = 0u64;
    for index in 0..count {
        total = total.wrapping_add(black_box(index));
    }
    black_box(total);
}

fn quadratic(count: u64) {
    for _ in 0..count {
        linear(count);
    }
}

#[test]
fn the_meter_names_its_unit() {
    println!("work meter: {:?}", unit());
}

#[test]
fn four_times_the_linear_work_measures_about_four_times() {
    let small = fewest(3, || linear(5_000_000));
    let large = fewest(3, || linear(20_000_000));
    let ratio = large.ratio_to(small);
    assert!(
        (2.0..8.0).contains(&ratio),
        "{large} against {small}: x{ratio:.2}"
    );
}

#[test]
fn four_times_the_quadratic_work_measures_over_eight_times() {
    let small = fewest(3, || quadratic(500));
    let large = fewest(3, || quadratic(2_000));
    let ratio = large.ratio_to(small);
    assert!(ratio > 8.0, "{large} against {small}: x{ratio:.2}");
}

#[test]
fn the_instruction_count_repeats_exactly_enough_to_compare() {
    if unit() != Unit::Instructions {
        return;
    }
    let first = spent(|| linear(1_000_000)).1;
    let second = spent(|| linear(1_000_000)).1;
    let drift = first.ratio_to(second);
    assert!((0.99..1.01).contains(&drift), "{first} against {second}");
}

#[test]
fn the_cpu_clock_resolves_a_tenth_of_a_millisecond() {
    if unit() != Unit::CpuNanos {
        return;
    }
    let readings: Vec<Work> = (0..20).map(|_| spent(|| linear(200_000)).1).collect();
    let resolved = readings
        .iter()
        .filter(|work| (1_000..5_000_000).contains(&work.amount()))
        .count();
    assert!(resolved >= 15, "{readings:?}");
}

#[test]
fn work_round_trips_through_its_text() {
    let work = Work::new(1_234, unit());
    assert_eq!(Work::parse(&work.encode()), Some(work));
}

#[test]
fn a_callgrind_dump_yields_its_total() {
    let dump = "version: 1\nevents: Ir\nsummary: 7\n\nfn=main\n1 5\ntotals: 12\n";
    assert_eq!(untwist_testing::work::callgrind::total_of(dump), Some(12));
    assert_eq!(
        untwist_testing::work::callgrind::total_of("events: Ir\n"),
        None
    );
}
