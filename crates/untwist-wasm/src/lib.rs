pub mod analysis;
mod flags;
mod limits;
#[cfg(any(target_arch = "wasm32", test))]
mod mem;
pub mod report;
mod shard_source;
mod stdio;

use limits::limits_of;
use untwist::{Isolation, Options, Pipeline};
use wasm_bindgen::prelude::wasm_bindgen;

use flags::{link_inline, with_input_map, MapFlags};
pub use flags::{map_flags, options_from, DEFAULT_MAX_MEMORY};
pub use stdio::{exit_code, stderr_of, stdout_of};

const USAGE_ERROR: u8 = 2;

#[cfg(all(target_arch = "wasm32", not(target_feature = "atomics")))]
#[global_allocator]
static ALLOCATOR: untwist::CountingAlloc<talc::wasm::WasmDynamicTalc> =
    untwist::CountingAlloc(talc::wasm::new_wasm_dynamic_allocator());

#[wasm_bindgen(getter_with_clone)]
pub struct RunOutput {
    pub stdout: String,
    pub stderr: String,
    pub code: u8,
    pub limits: String,
    pub source_map: String,
}

fn isolation(refused: bool) -> Isolation {
    Isolation {
        refused: if refused { vec![0] } else { Vec::new() },
        ..Isolation::default()
    }
}

fn source_map_of(result: &untwist::Output) -> String {
    if result.single_file && result.bundle.is_some() {
        return String::new();
    }
    result.source_map_json(0).unwrap_or_default()
}

fn run_with(source: &str, options: Options, maps: MapFlags) -> RunOutput {
    report::clock::register();
    let before = limits::fired();
    let mut result = Pipeline::new(with_input_map(options, source, maps)).run(source);
    let fired = limits::fired().since(before);
    link_inline(&mut result, maps);
    RunOutput {
        stdout: stdout_of(&result),
        stderr: stderr_of(&result),
        code: exit_code(&result),
        limits: limits_of(&result, fired),
        source_map: source_map_of(&result),
    }
}

#[derive(serde::Serialize)]
struct PassRow {
    name: &'static str,
    stage: &'static str,
    #[serde(rename = "unsafe")]
    unsafe_only: bool,
}

#[wasm_bindgen]
pub fn pass_table() -> String {
    let rows: Vec<PassRow> = untwist::PASSES
        .iter()
        .map(|pass| PassRow {
            name: pass.name,
            stage: pass.stage,
            unsafe_only: pass.unsafe_only,
        })
        .collect();
    serde_json::to_string(&rows).unwrap_or_default()
}

#[wasm_bindgen]
pub fn nesting_budget() -> u32 {
    limits::nesting_budget()
}

#[wasm_bindgen]
pub fn shadow_stack_bytes() -> u32 {
    limits::shadow_stack_bytes()
}

#[wasm_bindgen]
pub fn call_depth_cap() -> u32 {
    limits::call_depth_cap()
}

#[wasm_bindgen]
pub fn evaluator_nesting_cap() -> u32 {
    limits::evaluator_nesting_cap()
}

#[wasm_bindgen]
pub fn run(source: &str, flags: &str, refused: bool) -> RunOutput {
    match options_from(flags) {
        Ok(options) => run_with(
            source,
            Options {
                isolation: isolation(refused),
                ..options
            },
            map_flags(flags),
        ),
        Err(message) => RunOutput {
            stdout: String::new(),
            stderr: format!("error: {message}\n"),
            code: USAGE_ERROR,
            limits: String::new(),
            source_map: String::new(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::run;

    #[test]
    fn a_run_prints_the_code_with_one_trailing_newline_and_exits_zero() {
        let out = run("var a = !0;", "--no-unpack", false);
        assert_eq!(out.stdout, "var a = true;\n");
        assert_eq!(out.stderr, "");
        assert_eq!(out.code, 0);
        assert_eq!(out.limits, "");
    }

    #[test]
    fn a_refused_input_passes_through_with_the_workers_message_and_exits_three() {
        let out = run("var a = !0;", "", true);
        assert_eq!(out.stdout, "var a = !0;\n");
        assert_eq!(
            out.stderr,
            format!(
                "warning: input 1 was not processed: {}\n",
                untwist::WORKER_DIED
            )
        );
        assert_eq!(out.code, 3);
        assert_eq!(out.limits, "refused");
    }

    #[test]
    fn a_source_map_run_hands_back_the_map_and_leaves_the_code_alone() {
        let plain = run("var a = !0;", "--no-unpack", false);
        let mapped = run("var a = !0;", "--no-unpack --source-map", false);
        assert_eq!(plain.stdout, mapped.stdout);
        assert_eq!(plain.source_map, "");
        let map = untwist::source_map::parse(&mapped.source_map).expect("a source map");
        assert!(map.get_tokens().count() > 0);
        assert_eq!(map.get_source(0), Some(untwist::source_map::SOURCE_NAME));
    }

    #[test]
    fn an_unknown_flag_is_a_usage_error() {
        let out = run("a;", "--report json", false);
        assert_eq!(out.stdout, "");
        assert_eq!(out.stderr, "error: unsupported flag --report\n");
        assert_eq!(out.code, 2);
    }
}

#[wasm_bindgen]
pub fn load_library_table(bytes: &[u8]) -> bool {
    untwist::libraries::LibraryTables::from_gz_bytes(bytes).is_some_and(untwist::libraries::load)
}

#[wasm_bindgen]
pub fn library_tables() -> String {
    untwist::libraries::loaded_ids().join(",")
}

#[wasm_bindgen]
pub fn load_library_collection(index: &str, filters: &[u8]) -> String {
    match parsed_collection(index, filters) {
        Ok((collection, message)) => {
            untwist::libraries::attach(collection, None);
            message
        }
        Err(message) => message,
    }
}

#[wasm_bindgen]
pub fn load_library_collection_on_demand(index: &str, filters: &[u8]) -> String {
    match parsed_collection(index, filters) {
        Ok((_, message)) if !message.is_empty() => message,
        Ok(_) if filters.is_empty() => UNFILTERED.to_string(),
        Ok((collection, message)) => {
            untwist::libraries::attach(collection, Some(Box::new(shard_source::Page)));
            message
        }
        Err(message) => message,
    }
}

const UNFILTERED: &str = "the library collection has no filters, so its shards cannot be chosen";

fn parsed_collection(
    index: &str,
    filters: &[u8],
) -> Result<(untwist::libraries::Collection, String), String> {
    let mut collection =
        untwist::libraries::Collection::parse(index).map_err(|error| error.to_string())?;
    let message = match filters.is_empty() {
        true => String::new(),
        false => collection
            .attach_filters(filters)
            .err()
            .map(|error| error.to_string())
            .unwrap_or_default(),
    };
    Ok((collection, message))
}

#[wasm_bindgen]
pub fn library_failures() -> String {
    let failures = untwist::libraries::collection_status()
        .map(|status| status.failures)
        .unwrap_or_default();
    serde_json::to_string(&failures).unwrap_or_default()
}

#[wasm_bindgen]
pub fn load_library_shard(bytes: &[u8]) -> String {
    untwist::libraries::load_shard(bytes).unwrap_or_default()
}

#[wasm_bindgen]
pub fn library_wanted(source: &str) -> String {
    serde_json::to_string(&untwist::libraries::wanted_for(source)).unwrap_or_default()
}
