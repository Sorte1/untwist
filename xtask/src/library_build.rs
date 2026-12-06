use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use anyhow::{bail, Context, Result};
use serde_json::{json, Value};
use untwist_rename::library::table::Table;

use crate::library_cache::{self, Entry, Pin, Settings, Store};
use crate::library_collection::{
    checked, node, runtime_keys, safe_name, selection, untwist_binary, Selected, KEY_LIMIT, TOOLS,
};
use crate::library_table::{aggregate_npm, process_build, read_manifest};

const INTEGRITY: &str = "integrity.json";
const CACHE: &str = "cache";
const BUILD_FAILED: i32 = 1;

struct Unit<'a> {
    package: &'a Selected,
    version: String,
    cutoff: Option<String>,
    inputs: Option<Value>,
}

impl Unit<'_> {
    fn pinned(&self) -> String {
        format!("{}@{}", safe_name(&self.package.name), self.version)
    }

    fn key(&self) -> Option<String> {
        self.inputs.as_ref().map(library_cache::key)
    }

    fn install_dir(&self, work: &Path) -> PathBuf {
        work.join("pkgs").join(self.pinned())
    }

    fn builds_dir(&self, work: &Path) -> PathBuf {
        work.join("builds").join(safe_name(&self.package.name))
    }

    fn manifest(&self, work: &Path) -> PathBuf {
        self.builds_dir(work)
            .join(format!("{}.manifest.json", self.pinned()))
    }
}

pub struct BuildRun {
    pub untwist: Option<PathBuf>,
    pub jobs: usize,
    pub only: Option<String>,
    pub wrap: Option<String>,
    pub cache: Option<PathBuf>,
    pub keep_builds: bool,
}

struct BuildContext<'a> {
    root: &'a Path,
    work: &'a Path,
    untwist: PathBuf,
    wrap: Option<&'a str>,
    store: Store,
    keep_builds: bool,
}

enum Prepared {
    Manifest,
    NoBuild,
}

fn integrities(root: &Path, work: &Path, wrap: Option<&str>) -> Result<BTreeMap<String, String>> {
    let out = work.join(INTEGRITY);
    let mut command = node(root, wrap, "integrity.mjs");
    command.arg(work.join("selection.json")).arg(&out);
    if let Err(error) = checked(command, "integrity.mjs") {
        eprintln!("{error:#}: building without the cache where an integrity is missing");
    }
    let Ok(text) = std::fs::read_to_string(&out) else {
        return Ok(BTreeMap::new());
    };
    Ok(serde_json::from_str(&text)?)
}

fn units<'a>(
    packages: &'a [Selected],
    integrity: &BTreeMap<String, String>,
    settings: &Settings,
) -> Vec<Unit<'a>> {
    packages
        .iter()
        .flat_map(|package| {
            package.versions.iter().map(move |version| {
                let cutoff = package
                    .cutoffs
                    .get(version)
                    .or(package.taken.as_ref())
                    .cloned();
                let inputs =
                    integrity
                        .get(&format!("{}@{version}", package.name))
                        .map(|integrity| {
                            library_cache::inputs(
                                &Pin {
                                    name: &package.name,
                                    version,
                                    integrity,
                                    cutoff: cutoff.as_deref(),
                                },
                                settings,
                            )
                        });
                Unit {
                    package,
                    version: version.clone(),
                    cutoff,
                    inputs,
                }
            })
        })
        .collect()
}

fn verify_integrity(install: &Path, unit: &Unit<'_>) -> Result<()> {
    let Some(expected) = unit
        .inputs
        .as_ref()
        .and_then(|inputs| inputs["integrity"].as_str())
    else {
        return Ok(());
    };
    let lock = install.join("package-lock.json");
    let value: Value = serde_json::from_str(
        &std::fs::read_to_string(&lock).with_context(|| format!("read {}", lock.display()))?,
    )?;
    let found = value["packages"][format!("node_modules/{}", unit.package.name)]["integrity"]
        .as_str()
        .unwrap_or_default();
    if found != expected {
        bail!("installed tarball integrity {found:?} is not the registry's {expected:?}");
    }
    Ok(())
}

fn prepare(context: &BuildContext<'_>, unit: &Unit<'_>) -> Result<Prepared> {
    let install = unit.install_dir(context.work);
    let mut command = node(context.root, context.wrap, "install.mjs");
    command
        .arg(&install)
        .arg(&unit.package.name)
        .arg(&unit.version);
    if let Some(cutoff) = &unit.cutoff {
        command.arg(cutoff);
    }
    checked(command, "install.mjs")?;
    verify_integrity(&install, unit)?;
    if unit.manifest(context.work).exists() {
        return Ok(Prepared::Manifest);
    }
    let mut command = node(context.root, context.wrap, "build.mjs");
    command
        .arg(&install)
        .arg(&unit.package.name)
        .arg(&unit.version)
        .arg(unit.builds_dir(context.work));
    let status = command.status().context("running build.mjs")?;
    match (status.success(), status.code()) {
        (true, _) => Ok(Prepared::Manifest),
        (false, Some(BUILD_FAILED)) => Ok(Prepared::NoBuild),
        _ => bail!("build.mjs failed: {status}"),
    }
}

fn observe_unit(context: &BuildContext<'_>, unit: &Unit<'_>) -> Result<(Entry, bool)> {
    let manifest = read_manifest(&unit.manifest(context.work))?;
    let builds_dir = unit.builds_dir(context.work);
    let mut entry = Entry::default();
    let mut clean = true;
    for index in 0..manifest.builds_len() {
        match process_build(
            &context.untwist,
            &builds_dir,
            manifest.build(index),
            &manifest,
        ) {
            Ok((rows, found)) => {
                entry.rows.extend(rows);
                entry.keys.extend(found);
            }
            Err(error) => {
                eprintln!("{}: {error:#}", unit.package.name);
                clean = false;
            }
        }
    }
    Ok((entry, clean))
}

fn remove_unit_files(context: &BuildContext<'_>, unit: &Unit<'_>) -> Result<()> {
    let manifest_path = unit.manifest(context.work);
    if let Ok(manifest) = read_manifest(&manifest_path) {
        for file in manifest.build_files() {
            let _ = std::fs::remove_file(unit.builds_dir(context.work).join(file));
        }
    }
    let _ = std::fs::remove_file(&manifest_path);
    let install = unit.install_dir(context.work);
    if install.exists() {
        std::fs::remove_dir_all(&install)
            .with_context(|| format!("remove {}", install.display()))?;
    }
    Ok(())
}

fn build_unit(context: &BuildContext<'_>, unit: &Unit<'_>) -> Result<Entry> {
    let (entry, clean) = match prepare(context, unit)? {
        Prepared::Manifest => observe_unit(context, unit)?,
        Prepared::NoBuild => (Entry::default(), true),
    };
    if let (Some(inputs), true) = (&unit.inputs, clean) {
        context.store.write(inputs, &entry)?;
        if !context.keep_builds {
            remove_unit_files(context, unit)?;
        }
    }
    Ok(entry)
}

fn cached(store: &Store, unit: &Unit<'_>) -> bool {
    let Some(key) = unit.key() else {
        return false;
    };
    if !store.has(&key) {
        return false;
    }
    match store.read(&key) {
        Ok(_) => true,
        Err(error) => {
            eprintln!("{}: {error:#}; building it again", unit.pinned());
            false
        }
    }
}

fn build_missing(
    context: &BuildContext<'_>,
    missing: &[&Unit<'_>],
    jobs: usize,
) -> BTreeMap<String, Entry> {
    let next = AtomicUsize::new(0);
    let done = AtomicUsize::new(0);
    let built: Mutex<BTreeMap<String, Entry>> = Mutex::new(BTreeMap::new());
    std::thread::scope(|scope| {
        for _ in 0..jobs.max(1) {
            scope.spawn(|| loop {
                let index = next.fetch_add(1, Ordering::Relaxed);
                let Some(unit) = missing.get(index) else {
                    break;
                };
                let started = std::time::Instant::now();
                let result = build_unit(context, unit);
                let finished = done.fetch_add(1, Ordering::Relaxed) + 1;
                match result {
                    Ok(entry) => {
                        eprintln!(
                            "{}: {} observations in {:.0?} ({finished}/{})",
                            unit.pinned(),
                            entry.rows.len(),
                            started.elapsed(),
                            missing.len()
                        );
                        built
                            .lock()
                            .expect("built lock")
                            .insert(unit.pinned(), entry);
                    }
                    Err(error) => eprintln!("{}: {error:#}", unit.pinned()),
                }
            });
        }
    });
    built.into_inner().expect("built lock")
}

fn table_package(work: &Path, package: &Selected, entries: Vec<Entry>) -> Result<()> {
    let out = work
        .join("tables")
        .join(format!("{}.table.gz", safe_name(&package.name)));
    let mut observed = Vec::new();
    let mut keys: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for entry in entries {
        observed.extend(entry.rows);
        for (key, module) in entry.keys {
            keys.entry(key).or_default().insert(module);
        }
    }
    let rows = aggregate_npm(observed);
    std::fs::create_dir_all(out.parent().context("a tables folder")?)?;
    crate::library_gz::write(&out, &Table::from_rows(&rows).write(&package.name))?;
    let mut by_label: BTreeMap<String, BTreeMap<String, usize>> = BTreeMap::new();
    for (key, modules) in keys {
        for module in &modules {
            if let Some(owner) = crate::library_table::parse_npm_key(module) {
                *by_label
                    .entry(owner.label)
                    .or_default()
                    .entry(key.clone())
                    .or_default() += 1;
            }
        }
    }
    let labels: BTreeMap<String, Vec<String>> = by_label
        .into_iter()
        .map(|(label, counts)| {
            let mut ranked: Vec<(String, usize)> = counts.into_iter().collect();
            ranked.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            ranked.truncate(KEY_LIMIT);
            let mut keys: Vec<String> = ranked.into_iter().map(|(key, _)| key).collect();
            keys.sort();
            (label, keys)
        })
        .collect();
    std::fs::write(
        out.with_extension("").with_extension("keys.json"),
        serde_json::to_string_pretty(&json!({ "labels": labels }))? + "\n",
    )?;
    eprintln!("{}: {} rows", package.name, rows.len());
    Ok(())
}

fn package_entries(
    store: &Store,
    units: &[Unit<'_>],
    package: &Selected,
    built: &mut BTreeMap<String, Entry>,
) -> Result<Vec<Entry>> {
    let mut entries = Vec::new();
    for unit in units
        .iter()
        .filter(|unit| std::ptr::eq(unit.package, package))
    {
        if let Some(entry) = built.remove(&unit.pinned()) {
            entries.push(entry);
            continue;
        }
        if let Some(key) = unit.key().filter(|key| store.has(key)) {
            entries.push(store.read(&key)?);
        }
    }
    Ok(entries)
}

pub(crate) fn build(root: &Path, work: &Path, run: &BuildRun) -> Result<()> {
    let only = run.only.as_deref();
    let wrap = run.wrap.as_deref();
    let untwist = untwist_binary(root, run.untwist.as_deref())?;
    runtime_keys(root, work, &untwist, wrap)?;
    let packages: Vec<Selected> = selection(work)?
        .into_iter()
        .filter(|package| only.is_none_or(|only| only.split(',').any(|name| name == package.name)))
        .collect();
    if only.is_none() {
        let _ = std::fs::remove_dir_all(work.join("tables"));
    }
    let settings = Settings::read(&root.join(TOOLS))?;
    let integrity = integrities(root, work, wrap)?;
    let units = units(&packages, &integrity, &settings);
    let cache = run.cache.clone().unwrap_or_else(|| work.join(CACHE));
    let context = BuildContext {
        root,
        work,
        untwist,
        wrap,
        store: Store::new(&cache),
        keep_builds: run.keep_builds,
    };
    let missing: Vec<&Unit<'_>> = units
        .iter()
        .filter(|unit| !cached(&context.store, unit))
        .collect();
    eprintln!(
        "{} of {} package versions cached in {}, {} to build",
        units.len() - missing.len(),
        units.len(),
        cache.display(),
        missing.len()
    );
    let mut built = build_missing(&context, &missing, run.jobs);
    for package in &packages {
        let entries = package_entries(&context.store, &units, package, &mut built)?;
        if entries.is_empty() {
            eprintln!("{}: no build", package.name);
            continue;
        }
        if let Err(error) = table_package(work, package, entries) {
            eprintln!("{}: {error:#}", package.name);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library_collection::pack;
    use crate::library_table::Observed;
    use untwist_rename::library::table::{Role, RowData as Row};

    fn observed(exact: u64, label: &str, version: &str, own: &str) -> Observed {
        Observed {
            row: Row {
                loose: 80,
                exact,
                label: label.to_string(),
                versions: version.to_string(),
                module: "index".to_string(),
                role: Role::Function,
                own: Some(own.to_string()),
                inner: Vec::new(),
                outer: Vec::new(),
                specific: 3,
            },
            known: true,
        }
    }

    fn version_entry(version: &str, shift: u64) -> Entry {
        Entry {
            rows: vec![
                observed(100 + shift, "pkg", version, "parse"),
                observed(200, "pkg", version, "format"),
                observed(300, "dep", "0.1.0", "helper"),
                observed(400 + shift, "pkg", version, "render"),
            ],
            keys: vec![
                (
                    format!("key-{version}"),
                    format!("npm:pkg@{version}:index.js"),
                ),
                (
                    "shared-key".to_string(),
                    format!("npm:pkg@{version}:index.js"),
                ),
                ("dep-key".to_string(), "npm:dep@0.1.0:lib.js".to_string()),
            ],
        }
    }

    fn selected() -> Selected {
        Selected {
            name: "pkg".to_string(),
            versions: vec!["1.0.0".to_string(), "2.0.0".to_string()],
            taken: Some("2026-11-26".to_string()),
            cutoffs: BTreeMap::new(),
        }
    }

    fn settings_in(dir: &Path) -> Settings {
        for file in [
            "install.mjs",
            "build.mjs",
            "common.mjs",
            "browser.mjs",
            "sources.mjs",
            "package-lock.json",
            "matrix.json",
        ] {
            std::fs::write(dir.join(file), file).expect("tool file");
        }
        Settings::read(dir).expect("settings")
    }

    fn files_under(dir: &Path) -> BTreeMap<String, Vec<u8>> {
        let mut files = BTreeMap::new();
        let mut stack = vec![dir.to_path_buf()];
        while let Some(folder) = stack.pop() {
            for entry in std::fs::read_dir(&folder)
                .expect("folder")
                .map(|entry| entry.expect("entry"))
            {
                let path = entry.path();
                match path.is_dir() {
                    true => stack.push(path),
                    false => {
                        let name = path
                            .strip_prefix(dir)
                            .expect("inside")
                            .display()
                            .to_string();
                        files.insert(name, std::fs::read(&path).expect("file"));
                    }
                }
            }
        }
        files
    }

    fn reversed(entry: Entry) -> Entry {
        Entry {
            rows: entry.rows.into_iter().rev().collect(),
            keys: entry.keys.into_iter().rev().collect(),
        }
    }

    #[test]
    fn a_collection_packed_from_the_cache_is_byte_identical_to_a_fresh_one() {
        let temp = tempfile::tempdir().expect("temp dir");
        let (fresh_work, cached_work) = (temp.path().join("fresh"), temp.path().join("cached"));
        let tools = temp.path().join("tools");
        std::fs::create_dir_all(&tools).expect("tools");
        let settings = settings_in(&tools);
        let package = selected();
        let integrity = BTreeMap::from([
            ("pkg@1.0.0".to_string(), "sha512-one".to_string()),
            ("pkg@2.0.0".to_string(), "sha512-two".to_string()),
        ]);
        let packages = [package];
        let planned = units(&packages, &integrity, &settings);
        let fresh = vec![version_entry("1.0.0", 0), version_entry("2.0.0", 1)];
        table_package(&fresh_work, &packages[0], fresh).expect("fresh table");
        let store = Store::new(&temp.path().join("cache"));
        for (unit, entry) in planned
            .iter()
            .zip([version_entry("1.0.0", 0), version_entry("2.0.0", 1)])
        {
            store
                .write(unit.inputs.as_ref().expect("inputs"), &reversed(entry))
                .expect("cache write");
        }
        assert!(planned.iter().all(|unit| cached(&store, unit)));
        let entries = package_entries(&store, &planned, &packages[0], &mut BTreeMap::new())
            .expect("cached entries");
        table_package(&cached_work, &packages[0], entries).expect("cached table");
        let (fresh_out, cached_out) = (
            temp.path().join("fresh-out"),
            temp.path().join("cached-out"),
        );
        pack(&fresh_work, &fresh_out, "2026.11.26-e3", None, &[]).expect("fresh pack");
        pack(&cached_work, &cached_out, "2026.11.26-e3", None, &[]).expect("cached pack");
        let fresh_files = files_under(&fresh_out);
        assert!(fresh_files.len() >= 3);
        assert_eq!(fresh_files, files_under(&cached_out));
    }

    #[test]
    fn a_version_keeps_its_own_cutoff_in_the_key() {
        let temp = tempfile::tempdir().expect("temp dir");
        let settings = settings_in(temp.path());
        let mut package = selected();
        package
            .cutoffs
            .insert("1.0.0".to_string(), "2026-10-01".to_string());
        let integrity = BTreeMap::from([("pkg@1.0.0".to_string(), "sha512-one".to_string())]);
        let packages = [package];
        let planned = units(&packages, &integrity, &settings);
        assert_eq!(planned[0].cutoff.as_deref(), Some("2026-10-01"));
        assert_eq!(planned[1].cutoff.as_deref(), Some("2026-11-26"));
        assert!(planned[0].key().is_some());
        assert!(planned[1].key().is_none());
    }
}
