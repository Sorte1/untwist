mod bundle;
mod diagnostics;
mod library_imports;
mod maps;
mod options;
mod passes;
mod pipeline;
mod plan;
mod plugin;
mod printable;
mod report;
mod split_hint;
mod stats;
mod types;
#[cfg(feature = "view-split")]
mod view_split;
mod wasm;
mod wasm_graph;
mod write;

pub use bundle::{BundleListing, BundleOutput, FileOutput, ModuleOutput};
pub use library_imports::{ImportsReport, Kept, KeptReason, Replaced, PACKAGE_JSON};
pub use maps::{MapLink, MAP_SUFFIX};
pub use options::{Isolation, Options, Progress, ProgressSink, TestHooks, TypesMode, TEST_HOOKS};
pub use passes::{pass_named, PassInfo, PASSES};
pub use pipeline::{
    contained, job_width, Output, Pipeline, ADMIT_PANICKED, ANNEX_B_UNMODELLED,
    ANONYMOUS_SHELL_KEPT, ANONYMOUS_SHELL_SCOPED, ANONYMOUS_SHELL_STRIPPED, BUDGET_MEMORY_REACHED,
    BUDGET_TIME_REACHED, BUDGET_UNPACK, GUARD_KEPT_ACROSS_LINES, GUARD_ON_ONE_LINE,
    INTEGRITY_TEXT_CHANGED, NESTED_TOO_DEEP, OVER_MEMORY_REFUSED, OVER_TIME_REFUSED, OWN_FILE_READ,
    PANICKED, PARENTHESES_TOO_DEEP, PARSE_UNSUPPORTED, PIPELINE_NOTES, PRINT_TOO_LARGE,
    SOURCE_READER_UNGUARDED, SOURCE_READER_UNGUARDED_MODULE, SYNTAX_ERROR_REFUSED,
    TOO_LARGE_FOR_THE_BUDGET, TYPESCRIPT_IN_JAVASCRIPT, UNPACK_PANICKED, UNPACK_TEXT_TOO_DEEP,
    UNSAFE_LANE_DECODES, WORKER_DIED,
};
pub use pipeline::{DecodedSite, Snapshot, SnapshotCode};
#[cfg(feature = "refusal-spans")]
pub use pipeline::{RefusalSite, SiteAt};
pub use pipeline::{
    RestoreHolder, RestoredFile, SvelteFile, SvelteHolder, SOLID_NOT_BUILT, SOLID_PASS,
    SVELTE_NOT_BUILT, SVELTE_PASS,
};
pub use pipeline::{TYPES_KEPT_JS_NAMES, TYPES_NOT_BUILT, TYPES_PASS, TYPES_WITH_SOURCE_MAPS};
pub use plan::{input_names, is_safe_relative, PlanRefusal, PlannedFile};
pub use plugin::{PluginCtor, Plugins, Stage};
pub use printable::printable;
pub use report::{stage_rows, StageReport, StageRow};
pub use split_hint::SplitHint;
pub use stats::{CollisionStats, DecodeStats, RunStats};
pub use types::{typed_path, TypeCounts, TypesReport};
pub use untwist_core::budget::{
    memory_size as budget_memory_size, set_hard_limit as set_hard_memory_limit,
    timeout_secs as budget_timeout_secs, working_total as budget_working_total, CountingAlloc,
    Hit as BudgetHit,
};
pub use untwist_core::pass::{IterationTiming, Note, NoteKind, PassCtor, StopReason};
pub use untwist_core::source_map::{self, Coverage, OwnedSourceMap};
#[cfg(feature = "modern")]
pub use untwist_rename::modern::{
    parse_baseline as parse_modern_baseline, Baseline as ModernBaseline,
};
#[cfg(feature = "view-split")]
pub use view_split::{
    banner as view_split_banner, Origin as ViewOrigin, UnitKind as ViewUnitKind, UnitLibrary,
    ViewSplit, ViewUnit, INDEX_JSON as VIEW_INDEX_JSON, INDEX_MD as VIEW_INDEX_MD,
    UNITS_DIR as VIEW_UNITS_DIR,
};
#[cfg(feature = "modern")]
pub mod modern_report {
    pub use untwist_rename::modern::pass::NAME;
    pub use untwist_rename::modern::report::{detail, is_detail, Detail, Status};
}
pub use untwist_rename::RenameMode;

pub mod libraries {
    pub use untwist_rename::library::collection::{
        sha256_hex, Collection, CollectionError, Index, Package, Shard, INDEX, SCHEMA,
    };
    pub use untwist_rename::library::hints::package_hints;
    pub use untwist_rename::library::registry::{
        attach, collection_status, listed_but_unloaded, load_shard, provides, use_builtin, wanted,
        CollectionStatus, ShardSource,
    };
    pub use untwist_rename::library::table::{load, loaded_ids, LibraryTables};
    pub use untwist_rename::library::SHAPE_EPOCH;

    pub fn wanted_for(text: &str) -> Vec<String> {
        let alloc = oxc_allocator::Allocator::default();
        let parsed = untwist_core::parse::parse_program(&alloc, text);
        let keys = match untwist_core::parse::has_error(&parsed.diagnostics) {
            true => Default::default(),
            false => {
                let sem = untwist_core::semantic::build_scoping(&parsed.program);
                untwist_rename::library::program_keys(&parsed.program, &sem.scoping)
            }
        };
        wanted(text, &keys)
    }
}
pub use untwist_unpack::{Mapping, MappingMatcher};
pub use wasm::{
    SuppliedWasm, WasmCheck, WasmFile, WasmOrigin, WasmReference, WasmSupply, MAX_WASM_BYTES,
    WASM_DIR, WASM_PANICKED,
};
pub use write::{clean, stale_paths, OutputConflict, WriteReport, BUNDLE_JSON, DEOBFUSCATED};

pub fn all_pass_ctors<'a>() -> Vec<PassCtor<'a>> {
    let mut ctors = untwist_deobfuscate::js_confuser::ctors();
    ctors.extend(untwist_unminify::prepare_ctors());
    ctors.extend(untwist_unminify::transpile_ctors());
    ctors.extend(untwist_unminify::unminify_ctors());
    ctors.extend(untwist_unminify::tidy_ctors());
    ctors.extend(untwist_unminify::lexical_ctors());
    ctors.extend(untwist_deobfuscate::deobfuscate_ctors());
    ctors.extend(untwist_deobfuscate::cleanup_fixpoint_ctors());
    ctors.extend(untwist_deobfuscate::protections_ctors());
    ctors.extend(untwist_deobfuscate::cleanup_ctors());
    ctors.extend(untwist_jsx::jsx_ctors());
    ctors
}
