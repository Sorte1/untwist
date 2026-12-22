use untwist_wasm::report::{run_report, run_report_staged};

const CORE_JS: &[u8] = include_bytes!("../../untwist-libraries-corejs/data/core-js.table.gz");

fn fixture(path: &str) -> String {
    let full = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(path);
    std::fs::read_to_string(full).unwrap()
}

fn stage_names(report: &str) -> Vec<String> {
    let json: serde_json::Value = serde_json::from_str(report).unwrap();
    json["stages"]
        .as_array()
        .map(|rows| {
            rows.iter()
                .filter_map(|row| row["stage"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn modern_removes_core_js_polyfills_in_the_wasm_build() {
    untwist_wasm::load_library_table(CORE_JS);
    let source = fixture("modern/babel-usage.core-js-3.39.0.rollup-cjs.js");
    let plain = run_report(&source, "", false);
    let modern = run_report(&source, "--modern es2022", false);
    assert_eq!(modern.code(), 0, "{}", modern.stderr());
    assert!(modern.stdout().len() < plain.stdout().len());
    assert!(stage_names(&modern.report_json()).contains(&"modern".to_string()));
    assert!(!stage_names(&plain.report_json()).contains(&"modern".to_string()));
}

#[test]
fn modern_and_library_notes_are_info_and_the_module_list_is_grouped() {
    untwist_wasm::load_library_table(CORE_JS);
    let source = fixture("modern/babel-usage.core-js-3.39.0.rollup-cjs.terser.js");
    let modern = run_report(&source, "--modern es2022", false);
    let json: serde_json::Value = serde_json::from_str(&modern.report_json()).unwrap();
    let diagnostics = json["diagnostics"].as_array().unwrap();
    let from = |pass: &str| -> Vec<&serde_json::Value> {
        diagnostics
            .iter()
            .filter(|row| row["pass"] == pass)
            .collect()
    };
    let modern_rows = from("modern");
    assert_eq!(modern_rows.len(), 2, "{modern_rows:?}");
    assert!(modern_rows.iter().all(|row| row["level"] == "info"));
    assert!(from("library-names")
        .iter()
        .all(|row| row["level"] == "info"));
    let groups = json["modern"].as_array().unwrap();
    let kept: usize = groups
        .iter()
        .filter(|group| group["status"] == "kept")
        .map(|group| group["items"].as_array().unwrap().len())
        .sum();
    let removed: usize = groups
        .iter()
        .filter(|group| group["status"] == "removed")
        .map(|group| group["items"].as_array().unwrap().len())
        .sum();
    assert!(removed > 0, "{groups:?}");
    let summary = modern_rows[1]["message"].as_str().unwrap();
    assert!(
        summary.starts_with(&format!("removed {removed} of {} core-js", removed + kept)),
        "{summary}"
    );
}

#[test]
fn a_bad_baseline_is_a_usage_error() {
    let out = run_report("a;", "--modern es1999", false);
    assert_eq!(out.code(), 2);
    assert!(
        out.stderr().starts_with("error: --modern: "),
        "{}",
        out.stderr()
    );
}

#[test]
fn the_assumed_module_split_infers_rollup_boundaries_in_the_wasm_build() {
    let source = fixture("unpack-rollup-boundaries/synthetic-rollup3-wrapped/index.js");
    let split = run_report(
        &source,
        "--unsafe --split-hoisted --split-assume-modules",
        false,
    );
    assert_eq!(split.code(), 0, "{}", split.stderr());
    assert_eq!(split.module_count(), 10);
    assert_eq!(run_report(&source, "--unsafe", false).module_count(), 0);
}

#[test]
fn an_inline_source_map_ends_the_output() {
    let out = run_report("var a = !0;", "--no-unpack --source-map=inline", false);
    let last = out.stdout().lines().last().unwrap_or_default().to_string();
    assert!(
        last.starts_with("//# sourceMappingURL=data:application/json;"),
        "{last}"
    );
    let plain = run_report("var a = !0;", "--no-unpack", false);
    assert!(out.stdout().starts_with(plain.stdout().trim_end()));
    assert_eq!(
        run_report("a;", "--source-map=file", false).code(),
        2,
        "file maps need a folder"
    );
}

fn assumed_split(report: &str) -> bool {
    let json: serde_json::Value = serde_json::from_str(report).unwrap();
    json["detection"]["assumedSplit"].as_bool().unwrap_or(false)
}

#[test]
fn the_report_says_when_only_the_assumption_would_split_the_bundle() {
    let source = fixture("unpack-rollup-boundaries/synthetic-rollup3-wrapped/index.js");
    assert!(assumed_split(
        &run_report(&source, "--unsafe", false).report_json()
    ));
    assert!(assumed_split(
        &run_report(&source, "--unsafe --split-hoisted", false).report_json()
    ));
    let split = run_report(
        &source,
        "--unsafe --split-hoisted --split-assume-modules",
        false,
    );
    assert!(!assumed_split(&split.report_json()));
    assert!(!assumed_split(
        &run_report(&source, "--no-unpack", false).report_json()
    ));
    assert!(!assumed_split(
        &run_report("var a = !0;", "", false).report_json()
    ));
}

fn without_timings(json: serde_json::Value) -> serde_json::Value {
    match json {
        serde_json::Value::Object(fields) => fields
            .into_iter()
            .filter(|(key, _)| !key.ends_with("_ms") && key != "heapPeak")
            .map(|(key, value)| (key, without_timings(value)))
            .collect(),
        serde_json::Value::Array(items) => items.into_iter().map(without_timings).collect(),
        other => other,
    }
}

fn without_split(report: &str) -> serde_json::Value {
    let mut json = without_timings(serde_json::from_str(report).unwrap());
    if let Some(detection) = json["detection"].as_object_mut() {
        detection.remove("assumedSplit");
    }
    json
}

fn split_flags() -> [&'static str; 7] {
    [
        "",
        "--unsafe",
        "--unsafe --split-hoisted",
        "--unsafe --split-hoisted --split-assume-modules",
        "--unsafe --single-file",
        "--unsafe --source-map=inline",
        "--no-unpack",
    ]
}

#[test]
fn a_split_hint_asked_for_later_equals_the_hint_in_the_report() {
    let sources = [
        fixture("unpack-rollup-boundaries/synthetic-rollup3-wrapped/index.js"),
        include_str!("../../../fixtures/reference/unpack/webpack-5-object.js").to_string(),
        "var a = !0;".to_string(),
        "var a = ;".to_string(),
        String::new(),
    ];
    let mut hinted = 0;
    for source in &sources {
        for flags in split_flags() {
            let _warm = run_report(source, flags, false);
            let now = run_report(source, flags, false);
            let mut later = run_report_staged(source, flags, false, "split-later");
            assert_eq!(later.stdout(), now.stdout(), "{flags}");
            assert_eq!(later.stderr(), now.stderr(), "{flags}");
            assert!(!assumed_split(&later.report_json()), "{flags}");
            assert_eq!(
                without_split(&later.report_json()),
                without_split(&now.report_json()),
                "{flags}"
            );
            let expected = assumed_split(&now.report_json());
            hinted += usize::from(expected);
            assert_eq!(later.assumed_split(), expected, "{flags}");
            assert!(!later.assumed_split(), "the hint is given once");
        }
    }
    assert!(hinted >= 3, "{hinted}");
}

#[test]
fn a_run_that_did_not_ask_for_a_later_hint_has_none_pending() {
    let source = fixture("unpack-rollup-boundaries/synthetic-rollup3-wrapped/index.js");
    let mut out = run_report(&source, "--unsafe", false);
    assert!(assumed_split(&out.report_json()));
    assert!(!out.assumed_split());
}

#[test]
fn an_input_too_deep_to_parse_gets_no_split_hint_and_keeps_the_stack() {
    let depth = 100_000;
    let source = format!("var x = {}1{};", "[".repeat(depth), "]".repeat(depth));
    let report = std::thread::Builder::new()
        .stack_size(2 << 20)
        .spawn(move || run_report(&source, "", false).report_json())
        .unwrap()
        .join()
        .unwrap();
    assert!(!assumed_split(&report));
}
