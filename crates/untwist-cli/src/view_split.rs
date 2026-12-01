use std::fs;
use std::io::Write;
use std::path::Path;

use anyhow::{Context, Result};
use untwist::{printable, Output, ViewSplit, VIEW_INDEX_JSON, VIEW_INDEX_MD, VIEW_UNITS_DIR};

use crate::args::Args;
use crate::output::Written;

const STDOUT: &str = "stdout";
const STDERR: &str = "write to stderr";

enum Viewed {
    Code(String, String),
    Skipped(&'static str),
}

fn viewed(result: &Output, written: &Written) -> Result<Viewed> {
    let several = !result.single_file && result.codes.len() > 1;
    let Some(path) = &written.path else {
        if several {
            return Ok(Viewed::Skipped("the output is several files"));
        }
        let code = match result.single_file {
            true => result.concatenated().into_owned(),
            false => result.code().to_string(),
        };
        return Ok(Viewed::Code(code, STDOUT.to_string()));
    };
    if result.bundle.is_some() {
        return Ok(Viewed::Skipped(
            "the output is already split into module files",
        ));
    }
    if several {
        return Ok(Viewed::Skipped("the output is several files"));
    }
    let code = fs::read_to_string(path)
        .with_context(|| format!("read {}", printable(&path.display().to_string())))?;
    Ok(Viewed::Code(code, path.display().to_string()))
}

enum Cleared {
    Ready,
    Used,
    Foreign,
}

fn is_link(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|metadata| metadata.file_type().is_symlink())
}

fn remove_entry(path: &Path) -> Result<()> {
    let Ok(metadata) = fs::symlink_metadata(path) else {
        return Ok(());
    };
    if metadata.is_dir() {
        return Ok(());
    }
    fs::remove_file(path).with_context(|| format!("remove {}", path.display()))
}

fn own_unit(file: &str) -> bool {
    let Some(name) = file
        .strip_prefix(VIEW_UNITS_DIR)
        .and_then(|rest| rest.strip_prefix('/'))
    else {
        return false;
    };
    !name.is_empty()
        && !name.starts_with('.')
        && !name.contains(['/', '\\'])
        && name.ends_with(".js")
}

fn recorded_units(index: &Path) -> Option<Vec<String>> {
    let metadata = fs::symlink_metadata(index).ok()?;
    if !metadata.is_file() {
        return None;
    }
    let text = fs::read_to_string(index).ok()?;
    let value: serde_json::Value = serde_json::from_str(&text).ok()?;
    let units = value.get("units")?.as_array()?;
    units
        .iter()
        .map(|unit| unit.get("file")?.as_str().map(str::to_string))
        .collect()
}

fn clear(dir: &Path, force: bool) -> Result<Cleared> {
    let Ok(mut entries) = fs::read_dir(dir) else {
        return Ok(Cleared::Ready);
    };
    if entries.next().is_none() {
        return Ok(Cleared::Ready);
    }
    if !force {
        return Ok(Cleared::Used);
    }
    let Some(files) = recorded_units(&dir.join(VIEW_INDEX_JSON)) else {
        return Ok(Cleared::Foreign);
    };
    let units = dir.join(VIEW_UNITS_DIR);
    if is_link(&units) {
        return Ok(Cleared::Foreign);
    }
    for file in files.iter().filter(|file| own_unit(file)) {
        remove_entry(&dir.join(file))?;
    }
    for name in [VIEW_INDEX_JSON, VIEW_INDEX_MD] {
        remove_entry(&dir.join(name))?;
    }
    let _ = fs::remove_dir(&units);
    Ok(Cleared::Ready)
}

fn write_new(path: &Path, text: &str) -> Result<()> {
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .with_context(|| format!("write {}", path.display()))?;
    file.write_all(text.as_bytes())
        .with_context(|| format!("write {}", path.display()))
}

fn write_files(dir: &Path, split: &ViewSplit, code: &str) -> Result<()> {
    let units = dir.join(VIEW_UNITS_DIR);
    if is_link(&units) {
        anyhow::bail!("{} is a symbolic link", units.display());
    }
    fs::create_dir_all(&units).with_context(|| format!("create {}", dir.display()))?;
    for (name, text) in split.files(code) {
        write_new(&dir.join(&name), &text)?;
    }
    Ok(())
}

fn overlaps(dir: &Path, output: Option<&Path>) -> bool {
    let Some(output) = output else {
        return false;
    };
    match (dir.canonicalize(), output.canonicalize()) {
        (Ok(dir), Ok(output)) => output.starts_with(dir),
        _ => dir == output,
    }
}

pub fn emit(
    err: &mut dyn Write,
    args: &Args,
    result: &Output,
    written: &mut Written,
) -> Result<bool> {
    let Some(dir) = &args.view_split else {
        return Ok(false);
    };
    let shown = dir.display().to_string();
    let shown = printable(&shown);
    if overlaps(dir, args.output.as_deref()) || crate::is_protected_dir(dir)? {
        writeln!(
            err,
            "error: refusing to write the view split into {shown} (it holds the output, or it is the current directory, filesystem root, or the home directory)"
        )
        .context(STDERR)?;
        return Ok(true);
    }
    let (code, label) = match viewed(result, written)? {
        Viewed::Code(code, label) => (code, label),
        Viewed::Skipped(why) => {
            writeln!(err, "warning: no view split: {why}").context(STDERR)?;
            return Ok(false);
        }
    };
    let Some(split) = ViewSplit::of(&code, &label, result.banners_trusted()) else {
        writeln!(
            err,
            "warning: no view split: no runtime, module table or top-level statements to cut the output at"
        )
        .context(STDERR)?;
        return Ok(false);
    };
    match clear(dir, args.force)? {
        Cleared::Ready => {}
        Cleared::Used => {
            writeln!(err, "error: {shown} is not empty (use --force)").context(STDERR)?;
            return Ok(true);
        }
        Cleared::Foreign => {
            writeln!(
                err,
                "error: {shown} is not empty and holds no view split of an earlier run (pick an empty directory)"
            )
            .context(STDERR)?;
            return Ok(true);
        }
    }
    write_files(dir, &split, &code)?;
    written.view_split = Some(split);
    Ok(false)
}

pub fn summary(split: &ViewSplit) -> String {
    format!(
        "view split: {} units ({}, {} library, {} unmatched) of {} lines\n",
        split.units.len(),
        split.shape,
        split.library_units,
        split.unmatched_units,
        split.lines,
    )
}
