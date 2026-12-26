use untwist::{Options, Output, Pipeline};
use untwist_testing::work::{callgrind, spent};
use untwist_testing::{generated_bundle_present, js_files_in};

const INSTRUCTION_LIMIT: u64 = 11_500_000_000;

fn bundle_source() -> String {
    let (_, source) = js_files_in("fixtures/generated")
        .into_iter()
        .find(|(label, _)| label.ends_with("webpack-5mb.js"))
        .expect("the generated webpack bundle");
    assert!(
        source.len() >= 5_000_000,
        "the fixture shrank: {}",
        source.len()
    );
    source
}

fn unpack(source: &str) -> Output {
    let options = Options {
        deobfuscate: false,
        unminify: false,
        jsx: false,
        ..Options::default()
    };
    Pipeline::new(options).run(source)
}

fn assert_unpacked(out: Output) {
    let bundle = out
        .bundle
        .unwrap_or_else(|| panic!("no bundle: {:?}", out.notes));
    assert_eq!(bundle.kind, "webpack");
    assert!(bundle.modules.len() >= 1_000, "{}", bundle.modules.len());
}

#[test]
#[cfg_attr(
    debug_assertions,
    ignore = "a 5 MB bundle; run with cargo test --release -p untwist --test big_bundle"
)]
fn a_five_megabyte_webpack_bundle_is_unpacked() {
    if !generated_bundle_present() {
        return;
    }
    assert_unpacked(unpack(&bundle_source()));
}

#[test]
#[ignore = "counts instructions; the nightly runs it in release under tools/work-meter/callgrind.sh"]
fn a_five_megabyte_webpack_bundle_is_unpacked_within_the_instruction_limit() {
    assert!(
        callgrind::is_running() && cfg!(not(debug_assertions)),
        "run it in release under tools/work-meter/callgrind.sh"
    );
    let source = bundle_source();
    let (out, work) = spent(|| unpack(&source));
    println!("a 5 MB bundle: {work}");
    assert_unpacked(out);
    assert!(
        work.amount() <= INSTRUCTION_LIMIT,
        "{work} for a 5 MB bundle; the limit is {INSTRUCTION_LIMIT}"
    );
}
