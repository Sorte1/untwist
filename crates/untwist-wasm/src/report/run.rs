use untwist::{Isolation, Options, Pipeline, ProgressSink, SnapshotCode, SplitHint};
use untwist_eval::budget::default_fuel;
use wasm_bindgen::prelude::wasm_bindgen;

use super::clock;
use super::extras::Extras;
use super::links::links_json;
use super::schema::{bare_json, report_json, RunFacts};
use super::stages;
use super::strings::decoded_json;
use super::wasm_files::{settle, WasmFiles};
use crate::flags::{link_inline, map_flags, with_input_map, MapFlags};
use crate::limits::{self, limits_of};
use crate::{exit_code, isolation, options_from, stderr_of, stdout_of, USAGE_ERROR};

#[wasm_bindgen]
pub struct RunReport {
    stdout: String,
    stderr: String,
    code: u8,
    limits: String,
    report: String,
    bundle_json: Option<String>,
    modules: Vec<String>,
    snapshots: Vec<Option<String>>,
    decoded: String,
    decoded_count: u32,
    links: String,
    wasm: String,
    wasm_bytes: Vec<Vec<u8>>,
    svelte: String,
    solid: String,
    library_keys: Option<untwist::libraries::PrintedKeys>,
    pending_split: Option<PendingSplit>,
}

struct PendingSplit {
    hint: SplitHint,
    text: Option<String>,
}

impl PendingSplit {
    fn of(hint: SplitHint, result: &untwist::Output, stdout: &str) -> Option<Self> {
        let code = hint.text_of(result)?;
        let printed = stdout.strip_suffix('\n') == Some(code);
        Some(Self {
            hint,
            text: (!printed).then(|| code.to_string()),
        })
    }

    fn splits(self, stdout: &str) -> bool {
        let printed = stdout.strip_suffix('\n').unwrap_or(stdout);
        self.hint.splits(self.text.as_deref().unwrap_or(printed))
    }
}

#[wasm_bindgen]
impl RunReport {
    pub fn wasm_json(&self) -> String {
        self.wasm.clone()
    }

    pub fn svelte_json(&self) -> String {
        self.svelte.clone()
    }

    pub fn solid_json(&self) -> String {
        self.solid.clone()
    }

    pub fn wasm_bytes(&self, index: u32) -> Option<Vec<u8>> {
        let index = usize::try_from(index).ok()?;
        self.wasm_bytes.get(index).cloned()
    }

    #[wasm_bindgen(getter)]
    pub fn stdout(&self) -> String {
        self.stdout.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn stderr(&self) -> String {
        self.stderr.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn code(&self) -> u8 {
        self.code
    }

    #[wasm_bindgen(getter)]
    pub fn limits(&self) -> String {
        self.limits.clone()
    }

    pub fn report_json(&self) -> String {
        self.report.clone()
    }

    pub fn bundle_json(&self) -> Option<String> {
        self.bundle_json.clone()
    }

    pub fn module_count(&self) -> u32 {
        u32::try_from(self.modules.len()).unwrap_or(u32::MAX)
    }

    pub fn module_code(&self, index: u32) -> Option<String> {
        let index = usize::try_from(index).ok()?;
        self.modules.get(index).cloned()
    }

    pub fn links_json(&self) -> String {
        self.links.clone()
    }

    pub fn decoded_count(&self) -> u32 {
        self.decoded_count
    }

    pub fn decoded_strings_json(&self) -> String {
        self.decoded.clone()
    }

    pub fn snapshot_count(&self) -> u32 {
        u32::try_from(self.snapshots.len()).unwrap_or(u32::MAX)
    }

    pub fn snapshot_code(&self, index: u32) -> Option<String> {
        let index = usize::try_from(index).ok()?;
        self.snapshots.get(index).cloned().flatten()
    }

    pub fn assumed_split(&mut self) -> bool {
        self.pending_split
            .take()
            .is_some_and(|pending| pending.splits(&self.stdout))
    }

    pub fn library_wanted(&self) -> String {
        let keys = self.library_keys.as_ref();
        let printed = untwist::libraries::wanted_printed(&self.stdout, keys);
        let modules = self.modules.iter().filter(|code| !code.is_empty());
        let mut wanted: Vec<String> = Vec::new();
        for sha in printed
            .into_iter()
            .chain(modules.flat_map(|code| untwist::libraries::wanted_for(code)))
        {
            if !wanted.contains(&sha) {
                wanted.push(sha);
            }
        }
        serde_json::to_string(&wanted).unwrap_or_default()
    }
}

#[wasm_bindgen]
pub fn engine_info() -> String {
    serde_json::to_string(&super::schema::engine()).unwrap_or_default()
}

fn report_with(
    source: &str,
    options: Options,
    wasm: &WasmFiles,
    maps: MapFlags,
    split_later: bool,
) -> RunReport {
    clock::register();
    let fuel = options
        .fuel
        .unwrap_or_else(|| default_fuel(options.unsafe_transforms));
    let (fuel, max_iterations) = (Some(fuel), options.max_iterations);
    let before = limits::fired();
    let hint = SplitHint::of(&options);
    let mut result = Pipeline::new(with_input_map(options, source, maps)).run(source);
    let fired = limits::fired().since(before);
    link_inline(&mut result, maps);
    let unsettled = result.codes.clone();
    let (wasm, wasm_bytes) = settle(&mut result, wasm);
    let settled_unchanged = unsettled == result.codes;
    let stdout = stdout_of(&result);
    let stderr = stderr_of(&result);
    let code = exit_code(&result);
    let limits = limits_of(&result, fired);
    let pending_split = split_later
        .then(|| PendingSplit::of(hint, &result, &stdout))
        .flatten();
    let facts = RunFacts {
        source,
        stdout: &stdout,
        stderr: &stderr,
        limits: &limits,
        fuel,
        max_iterations,
        assumed_split: !split_later && hint.splits_when_assumed(&result),
    };
    let report = report_json(&result, &facts);
    let bundle_json = result
        .bundle
        .as_ref()
        .map(untwist::BundleOutput::bundle_json);
    let svelte = restore_json(&result, &result.svelte, untwist::SVELTE_PASS);
    let solid = restore_json(&result, &result.solid, untwist::SOLID_PASS);
    let modules = result
        .bundle
        .take()
        .map(|bundle| {
            bundle
                .modules
                .into_iter()
                .map(|module| module.code)
                .collect()
        })
        .unwrap_or_default();
    let links = result
        .statement_spans
        .as_deref()
        .filter(|_| settled_unchanged && !result.single_file && result.codes.len() == 1)
        .map(|spans| links_json(source, &stdout, spans))
        .unwrap_or_default();
    let decoded = decoded_json(&result.decoded_strings, source);
    let decoded_count = u32::try_from(result.decoded_strings.len()).unwrap_or(u32::MAX);
    let snapshots = std::mem::take(&mut result.snapshots)
        .into_iter()
        .map(|row| match row.code {
            SnapshotCode::Text(code) => Some(code),
            SnapshotCode::Unchanged | SnapshotCode::OverCap => None,
        })
        .collect();
    RunReport {
        stdout,
        stderr,
        code,
        limits,
        report,
        bundle_json,
        modules,
        snapshots,
        decoded,
        decoded_count,
        links,
        wasm,
        wasm_bytes,
        svelte,
        solid,
        library_keys: result.library_keys.take(),
        pending_split,
    }
}

#[derive(serde::Serialize)]
struct RestoreJson<'a> {
    files: &'a [untwist::RestoredFile],
    kept: Vec<&'a str>,
}

fn restore_json(result: &untwist::Output, files: &[untwist::RestoredFile], pass: &str) -> String {
    let kept = result
        .notes
        .iter()
        .filter(|note| note.pass == pass && note.message.contains(" kept as JS: "))
        .map(|note| note.message.as_str())
        .collect();
    serde_json::to_string(&RestoreJson { files, kept }).unwrap_or_default()
}

#[wasm_bindgen]
pub fn run_report(source: &str, flags: &str, refused: bool) -> RunReport {
    report_for(source, flags, refused, None, Extras::default())
}

#[wasm_bindgen]
pub fn run_report_staged(source: &str, flags: &str, refused: bool, extras: &str) -> RunReport {
    run_report_with_wasm(source, flags, refused, extras, &WasmFiles::default())
}

#[wasm_bindgen]
pub fn run_report_with_wasm(
    source: &str,
    flags: &str,
    refused: bool,
    extras: &str,
    files: &WasmFiles,
) -> RunReport {
    report_for_with(
        source,
        flags,
        refused,
        Some(stages::sink()),
        Extras::from_words(extras),
        files,
    )
}

fn report_for(
    source: &str,
    flags: &str,
    refused: bool,
    progress: Option<ProgressSink>,
    extras: Extras,
) -> RunReport {
    report_for_with(
        source,
        flags,
        refused,
        progress,
        extras,
        &WasmFiles::default(),
    )
}

fn report_for_with(
    source: &str,
    flags: &str,
    refused: bool,
    progress: Option<ProgressSink>,
    extras: Extras,
    wasm: &WasmFiles,
) -> RunReport {
    match options_from(flags) {
        Ok(options) => report_with(
            source,
            Options {
                isolation: Isolation {
                    progress,
                    ..isolation(refused)
                },
                refusal_spans: extras.refusals,
                stage_snapshots: extras.snapshot_cap(),
                decoded_strings: extras.strings,
                statement_spans: extras.links,
                library_keys: extras.libraries,
                ..options
            },
            wasm,
            map_flags(flags),
            extras.split_later,
        ),
        Err(message) => RunReport {
            stdout: String::new(),
            stderr: format!("error: {message}\n"),
            code: USAGE_ERROR,
            limits: String::new(),
            report: bare_json(),
            bundle_json: None,
            modules: Vec::new(),
            snapshots: Vec::new(),
            decoded: String::new(),
            decoded_count: 0,
            links: String::new(),
            wasm: String::new(),
            wasm_bytes: Vec::new(),
            svelte: String::new(),
            solid: String::new(),
            library_keys: None,
            pending_split: None,
        },
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex, PoisonError};

    use untwist::{Progress, ProgressSink};

    use super::{report_for, run_report, run_report_staged};
    use crate::report::{Extras, SCHEMA};
    use crate::run;

    const DECODED: &str = "function a() { var h = ['He', 'llo']; a = function () { return h; }; return a(); }\n\
        function b(c, d) { var e = a(); b = function (f, g) { f = f - 0x0; return e[f]; }; return b(c, d); }\n\
        console.log(b(0x0) + b(0x1));";

    fn stage_rows(report: &str) -> Vec<(String, u64)> {
        let value: serde_json::Value = serde_json::from_str(report).unwrap_or_default();
        value["stages"]
            .as_array()
            .map(|rows| {
                rows.iter()
                    .map(|row| {
                        let name = row["stage"].as_str().unwrap_or_default().to_string();
                        (name, row["changes"].as_u64().unwrap_or(0))
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    fn stages_of(source: &str, flags: &str) -> (Vec<&'static str>, super::RunReport) {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let into = Arc::clone(&seen);
        let sink = ProgressSink::new(move |progress| {
            if let Progress::StageBegins(name) = progress {
                into.lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .push(name);
            }
        });
        let out = report_for(source, flags, false, Some(sink), Extras::default());
        let names = seen.lock().unwrap_or_else(PoisonError::into_inner).clone();
        (names, out)
    }

    #[test]
    fn a_staged_run_announces_each_stage_in_order_and_prints_what_a_plain_run_prints() {
        let (names, staged) = stages_of(DECODED, "--rename simple");
        let plain = run_report(DECODED, "--rename simple", false);
        assert_eq!(staged.stdout(), plain.stdout());
        assert_eq!(staged.stderr(), plain.stderr());
        assert_eq!(staged.code(), plain.code());
        let rows = stage_rows(&staged.report_json());
        assert!(!rows.is_empty());
        assert_eq!(rows, stage_rows(&plain.report_json()));
        assert_eq!(names.first(), Some(&"parse"), "{names:?}");
        assert_eq!(names.get(1), Some(&"prepare"), "{names:?}");
        assert!(names.contains(&"print"), "{names:?}");
        let at = |stage: &str| names.iter().position(|name| *name == stage);
        for stage in ["deobfuscate", "unminify", "rename", "cleanup", "unpack"] {
            assert!(at(stage).is_some(), "{stage} missing from {names:?}");
        }
        assert!(at("deobfuscate") < at("unminify"), "{names:?}");
        assert!(at("cleanup") < at("unpack"), "{names:?}");
    }

    #[test]
    fn a_run_without_library_names_skips_the_library_stage() {
        let (with, _) = stages_of(DECODED, "");
        assert!(with.contains(&"library"), "{with:?}");
        let (without, _) = stages_of(DECODED, "--disable library-names,library-rename");
        assert!(!without.contains(&"library"), "{without:?}");
        assert_eq!(without.first(), Some(&"parse"), "{without:?}");
    }

    #[test]
    fn stages_left_out_by_the_flags_are_not_announced() {
        let (names, _) = stages_of(DECODED, "--no-deobfuscate --no-unminify --no-unpack");
        for stage in ["deobfuscate", "unminify", "cleanup", "unpack", "rename"] {
            assert!(!names.contains(&stage), "{stage} in {names:?}");
        }
    }

    #[test]
    fn the_staged_run_without_a_listener_is_the_plain_run() {
        let staged = run_report_staged(DECODED, "", false, "");
        let plain = run_report(DECODED, "", false);
        assert_eq!(staged.stdout(), plain.stdout());
        assert_eq!(staged.code(), plain.code());
    }

    const REFUSED_IN_SAFE: &str = "function a() { var h = ['He', 'llo']; a = function () { return h; }; return a(); }\n\
        function b(c, d) { var e = a(); b = function (f, g) { f = f - 0x0; return e[f]; }; return b(c, d); }\n\
        var k = 'x' + 1;\n\
        console.log(b(0x0) + b(0x1), window[k]);";

    fn refusal_sites(report: &str) -> Vec<serde_json::Value> {
        let value: serde_json::Value = serde_json::from_str(report).unwrap_or_default();
        value["refusalSites"]
            .as_array()
            .cloned()
            .unwrap_or_default()
    }

    fn slice_of(source: &str, site: &serde_json::Value) -> Option<String> {
        let units: Vec<u16> = source.encode_utf16().collect();
        let span = site["inputSpan"].as_array()?;
        let from = usize::try_from(span.first()?.as_u64()?).ok()?;
        let to = usize::try_from(span.get(1)?.as_u64()?).ok()?;
        String::from_utf16(units.get(from..to)?).ok()
    }

    #[test]
    fn asked_for_refusals_the_report_points_at_the_code_that_kept_the_decoder() {
        let wants = Extras::from_words("refusals");
        for prefix in ["", "var accent = \"\u{e9}\u{1f600}\";\n"] {
            let source = format!("{prefix}{REFUSED_IN_SAFE}");
            let out = report_for(&source, "", false, None, wants);
            let plain = run_report(&source, "", false);
            assert_eq!(out.stdout(), plain.stdout());
            assert_eq!(out.stderr(), plain.stderr());
            let sites = refusal_sites(&out.report_json());
            assert!(sites.iter().all(|site| site["layer"] == 0), "{sites:?}");
            let slices: Vec<String> = sites
                .iter()
                .filter_map(|site| slice_of(&source, site))
                .collect();
            assert!(
                slices.iter().any(|slice| slice == "window[k]"),
                "{slices:?} from {sites:?}"
            );
        }
    }

    #[test]
    fn without_the_extra_or_a_refusal_the_report_lists_no_sites() {
        let unasked = run_report_staged(REFUSED_IN_SAFE, "", false, "").report_json();
        assert!(!unasked.contains("refusalSites"), "{unasked}");
        let decoded = report_for(
            REFUSED_IN_SAFE,
            "--unsafe",
            false,
            None,
            Extras::from_words("refusals"),
        );
        assert!(refusal_sites(&decoded.report_json()).is_empty());
        assert!(!decoded.stdout().contains("b(0)"), "{}", decoded.stdout());
    }

    fn snapshot_rows(report: &str) -> Vec<(String, u64, String)> {
        let value: serde_json::Value = serde_json::from_str(report).unwrap_or_default();
        value["snapshots"]
            .as_array()
            .map(|rows| {
                rows.iter()
                    .map(|row| {
                        let stage = row["stage"].as_str().unwrap_or_default().to_string();
                        let kept = row["kept"].as_str().unwrap_or_default().to_string();
                        (stage, row["round"].as_u64().unwrap_or(0), kept)
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    #[test]
    fn asked_for_snapshots_a_run_keeps_the_code_after_each_stage_it_reports() {
        let wants = Extras {
            snapshots: true,
            ..Extras::default()
        };
        let out = report_for(DECODED, "--rename simple", false, None, wants);
        let plain = run_report(DECODED, "--rename simple", false);
        assert_eq!(out.stdout(), plain.stdout());
        let report = out.report_json();
        let rows = snapshot_rows(&report);
        let value: serde_json::Value = serde_json::from_str(&report).unwrap_or_default();
        let reported: Vec<(String, u64)> = value["stages"]
            .as_array()
            .map(|stages| {
                stages
                    .iter()
                    .map(|row| {
                        let stage = row["stage"].as_str().unwrap_or_default().to_string();
                        (stage, row["round"].as_u64().unwrap_or(0))
                    })
                    .collect()
            })
            .unwrap_or_default();
        assert!(!rows.is_empty());
        assert_eq!(u32::try_from(rows.len()).ok(), Some(out.snapshot_count()));
        assert_eq!(rows.first().map(|row| row.0.as_str()), Some("prepare"));
        for (stage, round, _) in &rows {
            assert!(
                reported.contains(&(stage.clone(), *round)),
                "{stage} {round} not in {reported:?}"
            );
        }
        for (index, (stage, _, kept)) in rows.iter().enumerate() {
            let code = out.snapshot_code(u32::try_from(index).unwrap_or(u32::MAX));
            assert_eq!(code.is_some(), kept == "text", "{stage} {kept}");
        }
        let texts: Vec<String> = (0..out.snapshot_count())
            .filter_map(|index| out.snapshot_code(index))
            .collect();
        assert!(texts.iter().any(|code| code.contains("b(0)")), "{texts:?}");
        assert!(
            texts.iter().any(|code| code.contains("\"Hello\"")),
            "{texts:?}"
        );
        assert!(rows.iter().any(|row| row.2 == "unchanged"), "{rows:?}");
    }

    #[test]
    fn without_the_extra_no_snapshot_is_printed() {
        let out = run_report_staged(DECODED, "", false, "refusals");
        assert_eq!(out.snapshot_count(), 0);
        assert!(!out.report_json().contains("\"snapshots\""));
    }

    #[test]
    fn asked_for_strings_a_run_lists_each_decoded_call_site_with_its_value() {
        let source = format!("var accent = \"\u{e9}\";\n{DECODED}");
        let out = report_for(&source, "", false, None, Extras::from_words("strings"));
        assert_eq!(out.stdout(), run_report(&source, "", false).stdout());
        assert_eq!(out.decoded_count(), 2);
        let table: serde_json::Value =
            serde_json::from_str(&out.decoded_strings_json()).unwrap_or_default();
        let units: Vec<u16> = source.encode_utf16().collect();
        let rows: Vec<(String, String)> = table["rows"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter_map(|row| {
                let from = usize::try_from(row[0].as_u64()?).ok()?;
                let to = usize::try_from(row[1].as_u64()?).ok()?;
                let call = String::from_utf16(units.get(from..to)?).ok()?;
                Some((call, row[2].as_str()?.to_string()))
            })
            .collect();
        assert_eq!(
            rows,
            [
                ("b(0x0)".to_string(), "He".to_string()),
                ("b(0x1)".to_string(), "llo".to_string())
            ]
        );
        assert_eq!(table["more"], 0);
    }

    fn linked(source: &str, flags: &str) -> (super::RunReport, Vec<(String, String)>) {
        let out = report_for(source, flags, false, None, Extras::from_words("links"));
        let rows: Vec<[usize; 4]> = serde_json::from_str(&out.links_json()).unwrap_or_default();
        let output: Vec<u16> = out.stdout().encode_utf16().collect();
        let input: Vec<u16> = source.encode_utf16().collect();
        let slice = |units: &[u16], from: usize, to: usize| {
            String::from_utf16(units.get(from..to).unwrap_or_default()).unwrap_or_default()
        };
        let pairs = rows
            .iter()
            .map(|row| {
                (
                    slice(&output, row[0], row[1]),
                    slice(&input, row[2], row[3]),
                )
            })
            .collect();
        (out, pairs)
    }

    #[test]
    fn asked_for_links_each_output_statement_points_at_the_input_it_came_from() {
        let source = format!("var accent = \"\u{e9}\";\n{DECODED}");
        let (out, pairs) = linked(&source, "");
        assert_eq!(out.stdout(), run_report(&source, "", false).stdout());
        assert!(
            pairs.contains(&(
                "console.log(\"Hello\");".to_string(),
                "console.log(b(0x0) + b(0x1));".to_string()
            )),
            "{pairs:?}"
        );
        assert!(
            pairs.contains(&(
                "var accent = \"\u{e9}\";".to_string(),
                "var accent = \"\u{e9}\";".to_string()
            )),
            "{pairs:?}"
        );
    }

    #[test]
    fn links_are_left_out_unless_asked_for_or_when_the_output_joins_several_texts() {
        assert_eq!(
            run_report_staged(DECODED, "", false, "refusals").links_json(),
            ""
        );
        let (single, pairs) = linked(DECODED, "--single-file");
        assert!(pairs.is_empty(), "{pairs:?} {}", single.links_json());
    }

    #[test]
    fn without_the_extra_no_string_is_listed() {
        let out = run_report_staged(DECODED, "", false, "refusals");
        assert_eq!(out.decoded_count(), 0);
        assert_eq!(out.decoded_strings_json(), "");
    }

    const COUNTER: &str = include_str!("../../../untwist-svelte/tests/fixtures/Counter.js");

    #[test]
    fn restore_svelte_lists_the_component_and_leaves_the_code_alone() {
        let plain = run_report(COUNTER, "", false);
        let restored = run_report(COUNTER, "--restore svelte", false);
        assert_eq!(plain.stdout(), restored.stdout());
        let json: serde_json::Value = serde_json::from_str(&restored.svelte_json()).unwrap();
        assert_eq!(json["files"][0]["path"], "Counter.svelte");
        assert!(json["files"][0]["code"]
            .as_str()
            .unwrap()
            .contains("$state(0)"));
        assert_eq!(json["kept"], serde_json::json!([]));
        let none: serde_json::Value = serde_json::from_str(&plain.svelte_json()).unwrap();
        assert_eq!(none["files"], serde_json::json!([]));
    }

    const SOLID_COUNTER: &str = include_str!("../../../untwist-solid/tests/fixtures/Counter.js");

    #[test]
    fn restore_solid_lists_the_component_and_leaves_the_code_alone() {
        let plain = run_report(SOLID_COUNTER, "", false);
        let restored = run_report(SOLID_COUNTER, "--restore solid", false);
        assert_eq!(plain.stdout(), restored.stdout());
        let json: serde_json::Value = serde_json::from_str(&restored.solid_json()).unwrap();
        assert_eq!(json["files"][0]["path"], "Counter.jsx");
        assert!(json["files"][0]["code"]
            .as_str()
            .unwrap()
            .contains("createSignal(0)"));
        assert_eq!(json["kept"], serde_json::json!([]));
        let none: serde_json::Value = serde_json::from_str(&plain.solid_json()).unwrap();
        assert_eq!(none["files"], serde_json::json!([]));
    }

    #[test]
    fn an_unknown_framework_is_a_usage_error() {
        assert_eq!(
            run_report(COUNTER, "--restore vue", false).code(),
            crate::USAGE_ERROR
        );
    }

    fn same(source: &str, flags: &str, refused: bool) {
        let expected = run(source, flags, refused);
        let actual = run_report(source, flags, refused);
        assert_eq!(actual.stdout(), expected.stdout);
        assert_eq!(actual.stderr(), expected.stderr);
        assert_eq!(actual.code(), expected.code);
        assert_eq!(actual.limits(), expected.limits);
    }

    #[test]
    fn the_report_run_equals_run_on_a_plain_input_a_refusal_and_a_usage_error() {
        same("var a = !0;", "--no-unpack", false);
        same("var a = !0;", "", true);
        same("a;", "--report json", false);
        same("var a = ;", "", false);
    }

    #[test]
    fn the_report_json_names_its_schema_and_the_engine() {
        let report = run_report("var a = !0;", "", false).report_json();
        assert!(report.starts_with(&format!(
            "{{\"schema\":\"{SCHEMA}\",\"engine\":{{\"version\":\""
        )));
        let value: serde_json::Value = serde_json::from_str(&report).unwrap_or_default();
        assert_eq!(value["engine"]["stepBudget"], 50_000_000);
        assert_eq!(value["sizes"]["inputBytes"], 11);
        assert_eq!(value["limits"]["fuelCap"], 50_000_000);
        assert!(value["stages"]
            .as_array()
            .is_some_and(|rows| !rows.is_empty()));
    }

    #[test]
    fn the_report_json_carries_the_same_run_stats_as_the_cli_report() {
        let source = "function a() { var h = ['He', 'llo']; a = function () { return h; }; return a(); }\n\
            function b(c, d) { var e = a(); b = function (f, g) { f = f - 0x0; return e[f]; }; return b(c, d); }\n\
            var x = 1; function g(p, q) { return x + p + q; }\n\
            console.log(b(0x0) + b(0x1), g(1, 2));";
        let report = run_report(source, "--rename simple", false).report_json();
        let value: serde_json::Value = serde_json::from_str(&report).unwrap_or_default();
        let native =
            untwist::Pipeline::new(crate::options_from("--rename simple").unwrap()).run(source);
        assert_eq!(value["stats"], serde_json::to_value(native.stats).unwrap());
        assert!(
            value["stats"]["decode"]["units"].as_u64().unwrap_or(0) >= 1,
            "{value}"
        );
        assert!(
            value["stats"]["decode"]["peakCallDepth"]
                .as_u64()
                .unwrap_or(0)
                >= 1,
            "{value}"
        );
    }

    #[test]
    fn a_bundle_hands_out_each_module_code_once_split() {
        let source = include_str!("../../../../fixtures/reference/unpack/webpack-5-object.js");
        let out = run_report(source, "--unsafe", false);
        assert!(out.module_count() > 0);
        assert!(out.module_code(0).is_some());
        assert!(out.module_code(out.module_count()).is_none());
    }

    fn module_slices(source: &str) -> Vec<(String, String)> {
        let out = run_report(source, "--unsafe", false);
        let report: serde_json::Value =
            serde_json::from_str(&out.report_json()).unwrap_or_default();
        let units: Vec<u16> = out.stdout().encode_utf16().collect();
        let modules = report["bundle"]["modules"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        modules
            .iter()
            .enumerate()
            .filter_map(|(index, module)| {
                let span = module["span"].as_array()?;
                let from = usize::try_from(span.first()?.as_u64()?).ok()?;
                let to = usize::try_from(span.get(1)?.as_u64()?).ok()?;
                let slice = String::from_utf16(units.get(from..to)?).ok()?;
                let code = out.module_code(u32::try_from(index).ok()?)?;
                Some((slice, code))
            })
            .collect()
    }

    fn a_string_of(code: &str) -> Option<&str> {
        let start = code.find('"')?;
        let rest = code.get(start + 1..)?;
        rest.find('"')
            .and_then(|end| rest.get(..end))
            .filter(|text| !text.is_empty())
    }

    #[test]
    fn module_spans_slice_the_processed_bundle_text_in_utf16_units() {
        let source = include_str!("../../../../fixtures/reference/unpack/webpack-5-object.js");
        let accented = format!("\"é😀\";\n{source}");
        assert_ne!(accented, source);
        for input in [source, accented.as_str()] {
            let slices = module_slices(input);
            assert!(slices.len() >= 2, "{} modules carried a span", slices.len());
            for (slice, code) in &slices {
                let marker = a_string_of(code).unwrap_or("");
                assert!(
                    slice.contains(marker),
                    "the slice {slice:?} lacks {marker:?} from {code:?}"
                );
                assert!(
                    slice.starts_with('{') && slice.ends_with('}'),
                    "the slice {slice:?} is not the factory body"
                );
            }
        }
    }
}
