use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{bail, Context, Result};
use serde_json::Value;
use untwist_rename::library::collection::{
    bloom_file, sha256_hex, FileRef, Index, Package, Shard, INDEX, SCHEMA,
};
use untwist_rename::library::table::{Role, RowData as Row, Table};
use untwist_rename::library::SHAPE_EPOCH;

use crate::library_build::{build, BuildRun};
use crate::library_shards::Blooms;

pub(crate) const TOOLS: &str = "tools/library-collection";
const RUNTIMES: &str = "runtimes";
const RUNTIME_KEYS: &str = "runtimes.keys";
const MIN_UNIT_TOKENS: u32 = 12;
const LANES: [&[&str]; 2] = [&[], &["--unsafe"]];
pub(crate) const PINNED_LIBRARIES: [&str; 2] = ["--libraries", "builtin"];
const BABEL_6_HELPERS: [&str; 3] = [
    "sliceIterator",
    "possibleConstructorReturn",
    "interopRequireDefault",
];
const SHARDS: &str = "shards";
const SHARED_LABELS: usize = 8;
const POPULARITY: &str = "popularity.json";
const OVERRIDES: &str = "overrides.json";
pub(crate) const KEY_LIMIT: usize = 300;
const CURATED_DIRS: [&str; 2] = [
    "crates/untwist-libraries-core/data",
    "crates/untwist-libraries-corejs/data",
];

#[derive(clap::Args, Debug)]
pub struct Request {
    #[command(subcommand)]
    pub action: Action,
}

#[derive(clap::Subcommand, Debug)]
pub enum Action {
    Select {
        #[arg(long)]
        work: PathBuf,
        #[arg(long, default_value_t = 200)]
        top: usize,
        #[arg(long, default_value_t = 4)]
        max_versions: usize,
        #[arg(long)]
        wanted: Option<PathBuf>,
        #[arg(long)]
        wrap: Option<String>,
    },
    Build {
        #[arg(long)]
        work: PathBuf,
        #[arg(long)]
        untwist: Option<PathBuf>,
        #[arg(long, default_value_t = 4)]
        jobs: usize,
        #[arg(long)]
        only: Option<String>,
        #[arg(long)]
        wrap: Option<String>,
        #[arg(long)]
        cache: Option<PathBuf>,
        #[arg(long)]
        keep_builds: bool,
    },
    Epoch,
    Pack {
        #[arg(long)]
        work: PathBuf,
        #[arg(long)]
        out: PathBuf,
        #[arg(long)]
        version: Option<String>,
        #[arg(long)]
        only: Option<String>,
        #[arg(long)]
        no_curated: bool,
    },
    Hints {
        files: Vec<PathBuf>,
        #[arg(long)]
        collection: Option<PathBuf>,
        #[arg(long)]
        log: Option<PathBuf>,
    },
}

pub fn run(root: &Path, request: &Request) -> Result<()> {
    match &request.action {
        Action::Select {
            work,
            top,
            max_versions,
            wanted,
            wrap,
        } => select(
            root,
            work,
            (*top, *max_versions),
            wanted.as_deref(),
            wrap.as_deref(),
        ),
        Action::Build {
            work,
            untwist,
            jobs,
            only,
            wrap,
            cache,
            keep_builds,
        } => build(
            root,
            work,
            &BuildRun {
                untwist: untwist.clone(),
                jobs: *jobs,
                only: only.clone(),
                wrap: wrap.clone(),
                cache: cache.clone(),
                keep_builds: *keep_builds,
            },
        ),
        Action::Epoch => {
            println!("{SHAPE_EPOCH}");
            Ok(())
        }
        Action::Pack {
            work,
            out,
            version,
            only,
            no_curated,
        } => {
            let curated = match no_curated {
                true => Vec::new(),
                false => curated_tables(root, only.as_deref())?,
            };
            let version = match version {
                Some(version) => version.clone(),
                None => default_version(work)?,
            };
            let ownership = Ownership {
                downloads: package_downloads(root, work)?,
                dropped: dropped_labels(&read_overrides(root)?),
            };
            pack_owned(work, out, (&version, only.as_deref()), &curated, &ownership)
        }
        Action::Hints {
            files,
            collection,
            log,
        } => hints(files, collection.as_deref(), log.as_deref()),
    }
}

pub(crate) fn node(root: &Path, wrap: Option<&str>, script: &str) -> Command {
    let tools = root.join(TOOLS);
    let mut command = match wrap {
        Some(wrapper) => {
            let mut parts = wrapper.split_whitespace();
            let mut command = Command::new(parts.next().unwrap_or("node"));
            command.args(parts).arg("node");
            command
        }
        None => Command::new("node"),
    };
    command.current_dir(&tools).arg(tools.join(script));
    command
}

pub(crate) fn checked(mut command: Command, what: &str) -> Result<()> {
    let status = command
        .status()
        .with_context(|| format!("running {what}"))?;
    if !status.success() {
        bail!("{what} failed");
    }
    Ok(())
}

fn select(
    root: &Path,
    work: &Path,
    (top, max_versions): (usize, usize),
    wanted: Option<&Path>,
    wrap: Option<&str>,
) -> Result<()> {
    let mut command = node(root, wrap, "select.mjs");
    command
        .arg("--out")
        .arg(work)
        .arg("--top")
        .arg(top.to_string())
        .arg("--max-versions")
        .arg(max_versions.to_string());
    if let Some(wanted) = wanted {
        command.arg("--wanted").arg(wanted);
    }
    checked(command, "select.mjs")
}

pub(crate) struct Selected {
    pub(crate) name: String,
    pub(crate) versions: Vec<String>,
    pub(crate) taken: Option<String>,
    pub(crate) cutoffs: BTreeMap<String, String>,
}

fn selection_json(work: &Path) -> Result<Value> {
    let path = work.join("selection.json");
    Ok(serde_json::from_str(
        &std::fs::read_to_string(&path).with_context(|| format!("read {}", path.display()))?,
    )?)
}

pub(crate) fn selection(work: &Path) -> Result<Vec<Selected>> {
    let value = selection_json(work)?;
    let taken = value["taken"].as_str().map(str::to_string);
    Ok(value["packages"]
        .as_array()
        .context("selection.json has no packages")?
        .iter()
        .filter_map(|package| {
            Some(Selected {
                name: package["name"].as_str()?.to_string(),
                versions: package["versions"]
                    .as_array()?
                    .iter()
                    .filter_map(|version| version.as_str().map(str::to_string))
                    .collect(),
                taken: taken.clone(),
                cutoffs: package["cutoffs"]
                    .as_object()
                    .into_iter()
                    .flatten()
                    .filter_map(|(version, date)| {
                        Some((version.clone(), date.as_str()?.to_string()))
                    })
                    .collect(),
            })
        })
        .collect())
}

#[derive(Default)]
pub(crate) struct Ownership {
    pub(crate) downloads: BTreeMap<String, u64>,
    pub(crate) dropped: BTreeSet<String>,
}

fn read_overrides(root: &Path) -> Result<Value> {
    let path = root.join(TOOLS).join(OVERRIDES);
    Ok(serde_json::from_str(
        &std::fs::read_to_string(&path).with_context(|| format!("read {}", path.display()))?,
    )?)
}

fn dropped_labels(overrides: &Value) -> BTreeSet<String> {
    overrides["drop_labels"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|label| label.as_str().map(str::to_string))
        .collect()
}

fn package_downloads(root: &Path, work: &Path) -> Result<BTreeMap<String, u64>> {
    let popularity = root.join(TOOLS).join(POPULARITY);
    let mut downloads: BTreeMap<String, u64> = match popularity.exists() {
        true => serde_json::from_str(
            &std::fs::read_to_string(&popularity)
                .with_context(|| format!("read {}", popularity.display()))?,
        )?,
        false => BTreeMap::new(),
    };
    let value = selection_json(work)?;
    downloads.extend(
        value["packages"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|package| {
                Some((
                    package["name"].as_str()?.to_string(),
                    package["downloads"].as_u64()?,
                ))
            }),
    );
    Ok(downloads)
}

fn default_version(work: &Path) -> Result<String> {
    let value = selection_json(work)?;
    let taken = value["taken"]
        .as_str()
        .context("selection.json has no date; pass --version")?;
    Ok(format!("{}-e{SHAPE_EPOCH}", taken.replace('-', ".")))
}

pub(crate) fn safe_name(name: &str) -> String {
    name.replace('/', "__")
}

pub(crate) fn untwist_binary(root: &Path, given: Option<&Path>) -> Result<PathBuf> {
    let target = std::env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join("target"));
    let binary = given.map_or_else(|| target.join("release/untwist"), Path::to_path_buf);
    if !binary.exists() {
        bail!("build first: cargo build --release -p untwist-cli");
    }
    Ok(binary)
}

fn unit_keys(text: &str, into: &mut BTreeSet<u64>) {
    let alloc = oxc_allocator::Allocator::default();
    let parsed = untwist_core::parse::parse_program(&alloc, text);
    if untwist_core::parse::has_error(&parsed.diagnostics) {
        return;
    }
    let sem = untwist_core::semantic::build_scoping(&parsed.program);
    for record in untwist_rename::library::unit_records(&parsed.program, &sem.scoping) {
        if record.loose.0 >= MIN_UNIT_TOKENS {
            into.insert(untwist_rename::library::table::exact_key(record.exact));
        }
    }
}

pub(crate) fn runtime_keys(
    root: &Path,
    work: &Path,
    untwist: &Path,
    wrap: Option<&str>,
) -> Result<()> {
    let keys_file = work.join(RUNTIME_KEYS);
    if keys_file.exists() {
        return Ok(());
    }
    let dir = work.join(RUNTIMES);
    let mut command = node(root, wrap, "runtimes.mjs");
    command.arg(&dir);
    checked(command, "runtimes.mjs")?;
    let mut builds: Vec<PathBuf> = std::fs::read_dir(&dir)?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "js"))
        .collect();
    builds.sort();
    let mut keys = BTreeSet::new();
    for build in &builds {
        for flags in LANES {
            let out = dir.join("out");
            let status = Command::new(untwist)
                .args(flags)
                .args(PINNED_LIBRARIES)
                .arg("-f")
                .arg("-o")
                .arg(&out)
                .arg(build)
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()?;
            if !status.success() {
                eprintln!("untwist failed on {}", build.display());
            }
            for entry in std::fs::read_dir(&out)
                .into_iter()
                .flatten()
                .filter_map(Result::ok)
            {
                if entry.path().extension().is_some_and(|ext| ext == "js") {
                    unit_keys(&std::fs::read_to_string(entry.path())?, &mut keys);
                }
            }
            let _ = std::fs::remove_dir_all(&out);
        }
    }
    let text: String = keys.iter().map(|key| format!("{key:016x}\n")).collect();
    std::fs::write(&keys_file, text)?;
    eprintln!(
        "{} bundler runtime shapes from {} builds",
        keys.len(),
        builds.len()
    );
    Ok(())
}

fn read_runtime_keys(work: &Path) -> Result<BTreeSet<u64>> {
    let Ok(text) = std::fs::read_to_string(work.join(RUNTIME_KEYS)) else {
        return Ok(BTreeSet::new());
    };
    text.lines()
        .map(|line| u64::from_str_radix(line.trim(), 16).context("a runtime key"))
        .collect()
}

fn helper_key(name: &str) -> String {
    name.trim_start_matches('_')
        .trim_end_matches(|ch: char| ch.is_ascii_digit() || ch == '$')
        .to_ascii_lowercase()
}

fn builtin_helper_names() -> BTreeSet<String> {
    let table = untwist_rename::library::table::current();
    table
        .rows
        .iter()
        .filter_map(|row| table.own(row))
        .map(helper_key)
        .filter(|name| name.len() >= 4)
        .chain(BABEL_6_HELPERS.iter().map(|name| helper_key(name)))
        .collect()
}

fn helper_like(row: &Row, helpers: &BTreeSet<String>) -> bool {
    row.own.as_deref().is_some_and(|own| {
        let explicit = BABEL_6_HELPERS.contains(&own);
        (own.starts_with('_') || explicit) && helpers.contains(&helper_key(own))
    })
}

fn table_rows(path: &Path) -> Result<Vec<Row>> {
    let table = Table::parse(&crate::library_gz::read(path)?)
        .with_context(|| format!("{} does not parse", path.display()))?;
    Ok(table
        .rows
        .iter()
        .chain(&table.order)
        .map(|row| table.data(row))
        .collect())
}

fn builtin_exact() -> BTreeSet<u64> {
    let table = untwist_rename::library::table::current();
    table.rows.iter().map(|row| row.exact).collect()
}

pub(crate) fn shared_exact(rows: &[Row], limit: usize) -> BTreeSet<u64> {
    let mut labels: BTreeMap<u64, BTreeSet<&str>> = BTreeMap::new();
    for row in rows.iter().filter(|row| row.role != Role::Order) {
        labels.entry(row.exact).or_default().insert(&row.label);
    }
    labels
        .into_iter()
        .filter(|(_, labels)| labels.len() >= limit)
        .map(|(exact, _)| exact)
        .collect()
}

type MergeKey = (u64, String, String, String, Option<(u32, Option<String>)>);

fn merged_rows(rows: Vec<Row>) -> Vec<Row> {
    let mut merged: BTreeMap<MergeKey, Row> = BTreeMap::new();
    for row in rows {
        let key = (
            row.exact,
            row.label.clone(),
            row.module.clone(),
            row.role.as_str().to_string(),
            (row.role == Role::Order).then(|| (row.specific, row.own.clone())),
        );
        match merged.get_mut(&key) {
            Some(known) => {
                let ranges = untwist_rename::library::union_ranges(
                    &untwist_rename::library::parse_ranges(&known.versions),
                    &untwist_rename::library::parse_ranges(&row.versions),
                );
                known.versions = ranges
                    .iter()
                    .map(|(low, high)| match low == high {
                        true => low.clone(),
                        false => format!("{low}~{high}"),
                    })
                    .collect::<Vec<_>>()
                    .join(",");
            }
            None => {
                merged.insert(key, row);
            }
        }
    }
    merged.into_values().collect()
}

fn read_keys(work: &Path) -> Result<BTreeMap<String, BTreeSet<String>>> {
    let mut keys: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let Ok(entries) = std::fs::read_dir(work.join("tables")) else {
        return Ok(keys);
    };
    for entry in entries {
        let path = entry?.path();
        if !path.to_string_lossy().ends_with(".keys.json") {
            continue;
        }
        let value: Value = serde_json::from_str(&std::fs::read_to_string(&path)?)?;
        for (label, list) in value["labels"].as_object().into_iter().flatten() {
            let set = keys.entry(label.clone()).or_default();
            set.extend(
                list.as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|key| key.as_str().map(str::to_string)),
            );
        }
    }
    Ok(keys)
}

pub(crate) fn write_content(dir: &Path, bytes: &[u8], extension: &str) -> Result<(String, String)> {
    let sha = sha256_hex(bytes);
    let file = format!("{SHARDS}/{sha}.{extension}");
    std::fs::write(dir.join(&file), bytes)?;
    Ok((file, sha))
}

pub(crate) fn versions_of(rows: &[Row]) -> Vec<String> {
    let mut versions: Vec<String> = rows
        .iter()
        .flat_map(|row| untwist_rename::library::parse_ranges(&row.versions))
        .flat_map(|(low, high)| [low, high])
        .collect();
    versions.sort_by(|a, b| {
        untwist_rename::library::version_key(a)
            .cmp(&untwist_rename::library::version_key(b))
            .then_with(|| a.cmp(b))
    });
    versions.dedup();
    versions
}

pub(crate) struct Curated {
    id: String,
    bytes: Vec<u8>,
    rows: Vec<Row>,
    keys: Vec<String>,
}

fn curated_tables(root: &Path, only: Option<&str>) -> Result<Vec<Curated>> {
    let wanted: Option<BTreeSet<&str>> = only.map(|only| only.split(',').collect());
    let mut paths: Vec<PathBuf> = CURATED_DIRS
        .iter()
        .flat_map(|dir| std::fs::read_dir(root.join(dir)).into_iter().flatten())
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.to_string_lossy().ends_with(".table.gz"))
        .collect();
    paths.sort();
    let mut curated = Vec::new();
    for path in paths {
        let text = crate::library_gz::read(&path)?;
        let id = text
            .lines()
            .next()
            .and_then(|line| line.split('\t').nth(2))
            .with_context(|| format!("{} has no table id", path.display()))?
            .to_string();
        let rows = table_rows(&path)?;
        let named = |wanted: &BTreeSet<&str>| {
            wanted.contains(id.as_str())
                || rows.iter().any(|row| wanted.contains(row.label.as_str()))
        };
        if wanted.as_ref().is_some_and(|wanted| !named(wanted)) {
            continue;
        }
        let keys_path = path.with_file_name(format!("{id}.keys.json"));
        let keys = match std::fs::read_to_string(&keys_path) {
            Ok(text) => serde_json::from_str::<Value>(&text)?["keys"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|key| key.as_str().map(str::to_string))
                .collect(),
            Err(_) => Vec::new(),
        };
        curated.push(Curated {
            id,
            bytes: std::fs::read(&path)?,
            rows,
            keys,
        });
    }
    Ok(curated)
}

pub(crate) fn range_of(versions: &[String]) -> String {
    match (versions.first(), versions.last()) {
        (Some(low), Some(high)) if low != high => format!("{low}~{high}"),
        (Some(low), _) => low.clone(),
        _ => String::new(),
    }
}

fn curated_package(out: &Path, curated: &Curated) -> Result<(Package, Blooms)> {
    let (file, sha256) = write_content(out, &curated.bytes, "utl")?;
    let versions = versions_of(&curated.rows);
    let label = curated
        .rows
        .first()
        .map_or_else(|| curated.id.clone(), |row| row.label.clone());
    let package = Package {
        id: curated.id.clone(),
        label,
        shards: vec![Shard {
            file,
            bytes: curated.bytes.len() as u64,
            sha256,
            versions: range_of(&versions),
            rows: curated.rows.len() as u64,
        }],
        versions,
        keys: curated.keys.clone(),
        curated: true,
    };
    let blooms = crate::library_shards::shard_blooms(&curated.id, &curated.rows);
    Ok((package, blooms))
}

#[cfg(test)]
pub(crate) fn pack(
    work: &Path,
    out: &Path,
    version: &str,
    only: Option<&str>,
    curated: &[Curated],
) -> Result<()> {
    pack_owned(work, out, (version, only), curated, &Ownership::default())
}

fn pack_owned(
    work: &Path,
    out: &Path,
    (version, only): (&str, Option<&str>),
    curated: &[Curated],
    ownership: &Ownership,
) -> Result<()> {
    let mut rows = Vec::new();
    let mut tables: Vec<PathBuf> = std::fs::read_dir(work.join("tables"))
        .context("no tables: run build first")?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.to_string_lossy().ends_with(".table.gz"))
        .collect();
    tables.sort();
    for path in &tables {
        rows.extend(table_rows(path)?);
    }
    if let Some(only) = only {
        let wanted: BTreeSet<&str> = only.split(',').collect();
        rows.retain(|row| wanted.contains(row.label.as_str()));
    }
    let curated_labels: BTreeSet<&str> = curated
        .iter()
        .flat_map(|table| &table.rows)
        .map(|row| row.label.as_str())
        .collect();
    let rows = merged_rows(rows);
    let builtin = builtin_exact();
    let runtimes = read_runtime_keys(work)?;
    let helpers = builtin_helper_names();
    let copies = crate::library_owners::vendored_copies(&rows, &ownership.downloads);
    let total = rows.len();
    let rows: Vec<Row> = rows
        .into_iter()
        .filter(|row| !copies.contains(&(row.label.clone(), row.exact)))
        .collect();
    let vendored = total - rows.len();
    let shared = shared_exact(&rows, SHARED_LABELS);
    let losers = crate::library_owners::popular_owners(&rows, &ownership.downloads);
    let before_owners = rows.len();
    let mut rows: Vec<Row> = rows
        .into_iter()
        .filter(|row| {
            row.role == Role::Order
                || shared.contains(&row.exact)
                || !losers.contains(&(row.label.clone(), row.exact))
        })
        .collect();
    let lost = before_owners - rows.len();
    let before_dropped = rows.len();
    rows.retain(|row| !ownership.dropped.contains(&row.label));
    let dropped_labels = before_dropped - rows.len();
    rows.retain(|row| !curated_labels.contains(row.label.as_str()));
    let known = |row: &Row| {
        row.role != Role::Order
            && (builtin.contains(&row.exact)
                || runtimes.contains(&row.exact)
                || helper_like(row, &helpers)
                || crate::library_owners::runtime_named(row))
    };
    let (kept, dropped): (Vec<Row>, Vec<Row>) = rows
        .into_iter()
        .partition(|row| !known(row) && !shared.contains(&row.exact));
    let dropped_builtin = dropped.iter().filter(|row| known(row)).count();
    let kept_rows = kept.len();
    let mut by_label: BTreeMap<String, Vec<Row>> = BTreeMap::new();
    for row in kept {
        by_label.entry(row.label.clone()).or_default().push(row);
    }
    std::fs::create_dir_all(out.join(SHARDS))?;
    let keys = read_keys(work)?;
    let mut packages = Vec::new();
    let mut blooms = Vec::new();
    for (label, rows) in &by_label {
        let (shards, package_blooms) = crate::library_shards::package_shards(out, label, rows)?;
        blooms.extend(package_blooms);
        packages.push(Package {
            id: label.clone(),
            label: label.clone(),
            versions: versions_of(rows),
            shards,
            keys: keys
                .get(label)
                .map(|set| set.iter().cloned().collect())
                .unwrap_or_default(),
            curated: false,
        });
    }
    for table in curated {
        let (package, package_blooms) = curated_package(out, table)?;
        blooms.extend(package_blooms);
        packages.push(package);
    }
    let bloom = bloom_file(&blooms);
    let (file, sha256) = write_content(out, &bloom, "bloom")?;
    let index = Index {
        schema: SCHEMA.to_string(),
        version: version.to_string(),
        shape_epoch: SHAPE_EPOCH,
        untwist: format!(">={}", env!("CARGO_PKG_VERSION")),
        packages,
        filters: Some(FileRef {
            file,
            sha256,
            bytes: bloom.len() as u64,
        }),
    };
    std::fs::write(
        out.join(INDEX),
        serde_json::to_string_pretty(&index)? + "\n",
    )?;
    let generated = index.packages.iter().filter(|package| !package.curated);
    if generated.clone().count() > 0 && generated.clone().all(|package| package.keys.is_empty()) {
        bail!("no package has string keys: the tables were built without literal keys");
    }
    eprintln!(
        "{} packages ({} curated, unfiltered), {} of {total} generated rows kept ({vendored} vendored copies, {lost} left to a more downloaded package, {dropped_labels} of dropped labels, {dropped_builtin} helper or bundler runtime shapes, {} in {SHARED_LABELS}+ packages)",
        index.packages.len(),
        curated.len(),
        kept_rows,
        dropped.len() - dropped_builtin
    );
    Ok(())
}

fn hint_names(text: &str) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    let valid = |name: &str| {
        let plain = |part: &str| {
            !part.is_empty()
                && part.len() <= 64
                && !part.starts_with('.')
                && part.bytes().all(|byte| {
                    byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"-._".contains(&byte)
                })
        };
        match name.split_once('/') {
            Some((scope, rest)) => scope.starts_with('@') && plain(&scope[1..]) && plain(rest),
            None => plain(name),
        }
    };
    for (at, _) in text.match_indices("node_modules/") {
        let rest = &text[at + "node_modules/".len()..];
        let end = rest
            .find(|ch: char| !(ch.is_ascii_alphanumeric() || "@/-._".contains(ch)))
            .unwrap_or(rest.len());
        let mut parts = rest[..end].split('/');
        let first = parts.next().unwrap_or_default();
        let name = match first.starts_with('@') {
            true => format!("{first}/{}", parts.next().unwrap_or_default()),
            false => first.to_string(),
        };
        if valid(&name) {
            names.insert(name);
        }
    }
    for (at, _) in text.match_indices("/*!") {
        let rest = text[at + 3..].trim_start();
        let word: String = rest
            .chars()
            .take_while(|ch| ch.is_ascii_alphanumeric() || "@/-._".contains(*ch))
            .collect();
        let after = rest[word.len()..].trim_start();
        let versioned = after.starts_with('v') || after.starts_with(|ch: char| ch.is_ascii_digit());
        let name = word.to_ascii_lowercase();
        if versioned && valid(&name) {
            names.insert(name);
        }
    }
    names
}

fn hints(files: &[PathBuf], collection: Option<&Path>, log: Option<&Path>) -> Result<()> {
    let known: BTreeSet<String> = match collection {
        Some(dir) => {
            let index: Index = serde_json::from_str(&std::fs::read_to_string(dir.join(INDEX))?)?;
            index
                .packages
                .into_iter()
                .map(|package| package.id)
                .collect()
        }
        None => BTreeSet::new(),
    };
    let mut found: BTreeSet<String> = BTreeSet::new();
    for file in files {
        let text = std::fs::read(file).with_context(|| format!("read {}", file.display()))?;
        found.extend(hint_names(&String::from_utf8_lossy(&text)));
    }
    let mut logged: BTreeSet<String> = log
        .and_then(|log| std::fs::read_to_string(log).ok())
        .map(|text| {
            text.lines()
                .map(str::to_string)
                .filter(|line| !line.is_empty())
                .collect()
        })
        .unwrap_or_default();
    for name in found.difference(&known) {
        println!("{name}");
        logged.insert(name.clone());
    }
    if let Some(log) = log {
        let text: String = logged.iter().map(|name| format!("{name}\n")).collect();
        std::fs::write(log, text)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use untwist_rename::library::table::Role;

    fn row(exact: u64, label: &str) -> Row {
        Row {
            loose: 1,
            exact,
            label: label.to_string(),
            versions: "1.0.0".to_string(),
            module: "index".to_string(),
            role: Role::Function,
            own: None,
            inner: Vec::new(),
            outer: Vec::new(),
            specific: 3,
        }
    }

    #[test]
    fn a_shape_in_three_packages_is_shared() {
        let rows = [
            row(1, "a"),
            row(1, "b"),
            row(1, "c"),
            row(2, "a"),
            row(2, "b"),
            row(3, "a"),
        ];
        assert_eq!(shared_exact(&rows, 3), BTreeSet::from([1]));
        assert_eq!(shared_exact(&rows, SHARED_LABELS), BTreeSet::new());
    }

    #[test]
    fn labels_listed_to_drop_are_read_from_the_overrides() {
        let overrides =
            serde_json::json!({"skip": ["ws"], "drop_labels": ["@vue/compiler-sfc", 3]});
        assert_eq!(
            dropped_labels(&overrides),
            BTreeSet::from(["@vue/compiler-sfc".to_string()])
        );
        assert!(dropped_labels(&serde_json::json!({})).is_empty());
    }

    #[test]
    fn the_same_row_from_two_tables_merges_its_versions() {
        let mut later = row(1, "a");
        later.versions = "2.0.0".to_string();
        let merged = merged_rows(vec![row(1, "a"), later]);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].versions, "1.0.0,2.0.0");
    }

    #[test]
    fn hints_come_from_node_modules_paths_and_license_banners() {
        let text = "/*! jQuery v3.7.1 | (c) */\n\"./node_modules/@vue/shared/dist/x.js\"\n// node_modules/lodash/lodash.js\n/*! not-a-version here */";
        let names: Vec<String> = hint_names(text).into_iter().collect();
        assert_eq!(names, ["@vue/shared", "jquery", "lodash"]);
    }
}
