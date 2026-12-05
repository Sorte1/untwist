use rmcp::schemars::{self, JsonSchema};
use serde::Deserialize;

#[derive(Clone, Copy, Debug, Default, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Lane {
    #[default]
    Default,
    Unsafe,
}

#[derive(Clone, Copy, Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Rename {
    None,
    Mangle,
    Simple,
    Smart,
    Unique,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Framework {
    Svelte,
    Solid,
}

#[derive(Clone, Copy, Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum LibrariesMode {
    Builtin,
    Cache,
    None,
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
pub struct Input {
    #[schemars(description = "JavaScript source text to process; give this or path")]
    pub code: Option<String>,
    #[schemars(
        description = "a JavaScript file inside the workspace (relative to its root); give this or code"
    )]
    pub path: Option<String>,
    #[schemars(
        description = "file name for code given inline, such as app.js or entry.mjs (the extension sets module or script)"
    )]
    pub name: Option<String>,
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
pub struct DeobfuscateParams {
    #[serde(flatten)]
    pub input: Input,
    #[schemars(
        description = "default keeps the input's behaviour under node; unsafe assumes built-ins are not patched and decodes more"
    )]
    pub lane: Option<Lane>,
    #[schemars(
        description = "rename identifiers: none (default), mangle, simple, smart (names machine-made bindings from evidence) or unique"
    )]
    pub rename: Option<Rename>,
    #[schemars(
        description = "also write compiled Svelte 5 or SolidJS components back as source files"
    )]
    pub restore: Option<Vec<Framework>>,
    #[schemars(
        description = "library fingerprints: builtin, cache (the collection `untwist libraries update` fetched) or none"
    )]
    pub libraries: Option<LibrariesMode>,
    #[schemars(description = "split a detected bundle into module files (default true)")]
    pub unpack: Option<bool>,
    #[schemars(description = "write every module into one deobfuscated.js (default false)")]
    pub single_file: Option<bool>,
    #[schemars(description = "seconds the run may take (default 300, at most 3600)")]
    pub timeout_secs: Option<u64>,
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
pub struct UnpackParams {
    #[serde(flatten)]
    pub input: Input,
    #[schemars(
        description = "also deobfuscate every module (default false: unpack and unminify only)"
    )]
    pub deobfuscate: Option<bool>,
    #[schemars(
        description = "default refuses a bundle whose modules could tell they were moved; unsafe assumes they cannot"
    )]
    pub lane: Option<Lane>,
    #[schemars(description = "also split a scope-hoisted (Rollup, Vite) bundle by a heuristic")]
    pub split_hoisted: Option<bool>,
    #[schemars(description = "library fingerprints: builtin, cache or none")]
    pub libraries: Option<LibrariesMode>,
    #[schemars(description = "seconds the run may take (default 300, at most 3600)")]
    pub timeout_secs: Option<u64>,
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
pub struct RestoreParams {
    #[serde(flatten)]
    pub input: Input,
    #[schemars(description = "frameworks to restore (default both svelte and solid)")]
    pub frameworks: Option<Vec<Framework>>,
    #[schemars(description = "default or unsafe lane for the code around the components")]
    pub lane: Option<Lane>,
    #[schemars(description = "seconds the run may take (default 300, at most 3600)")]
    pub timeout_secs: Option<u64>,
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReadParams {
    #[schemars(
        description = "a file or directory inside the workspace, such as an output path a tool returned"
    )]
    pub path: String,
    #[schemars(
        description = "first line to show (1-based, default 1); for a directory, the first entry"
    )]
    pub start_line: Option<usize>,
    #[schemars(description = "lines to show (default 200, at most 1000)")]
    pub max_lines: Option<usize>,
    #[schemars(
        description = "first character of every shown line (for minified files with very long lines)"
    )]
    pub start_column: Option<usize>,
    #[schemars(
        description = "plain text to find; lists line:column with a snippet instead of a page"
    )]
    pub search: Option<String>,
    #[schemars(description = "with search, ignore case")]
    pub ignore_case: Option<bool>,
    #[schemars(description = "with search, matches to list (default 40, at most 200)")]
    pub max_matches: Option<usize>,
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExplainParams {
    #[schemars(
        description = "note codes such as STRING_ARRAY_FOUND, or note lines copied from a report; empty lists every code"
    )]
    pub queries: Option<Vec<String>>,
    #[schemars(description = "with no queries, list only codes containing this text")]
    pub filter: Option<String>,
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FetchParams {
    #[schemars(
        description = "absolute http(s) URL of a page or a script; this tool uses the network, sends no cookies or credentials, and refuses private, loopback and link-local addresses"
    )]
    pub url: String,
    #[schemars(description = "also save inline <script> bodies (default true)")]
    pub include_inline: Option<bool>,
    #[schemars(description = "scripts to save at most (default 32, at most 64)")]
    pub max_scripts: Option<usize>,
}

#[derive(Clone, Copy, Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum LibrariesAction {
    Status,
    Update,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LibrariesParams {
    #[schemars(
        description = "status prints the cached collection; update downloads it from untwist.dev (network use)"
    )]
    pub action: LibrariesAction,
}
