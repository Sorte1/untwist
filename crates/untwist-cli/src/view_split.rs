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

fn clear(dir: &Path, force: bool) -> Result<bool> {
    let Ok(mut entries) = fs::read_dir(dir) else {
        return Ok(true);
    };
    if entries.next().is_none() {
        return Ok(true);
    }
    if !force {
        return Ok(false);
    }
    for name in [VIEW_INDEX_JSON, VIEW_INDEX_MD] {
        let path = dir.join(name);
        if path.is_file() {
            fs::remove_file(&path).with_context(|| format!("remove {}", path.display()))?;
        }
    }
    let units = dir.join(VIEW_UNITS_DIR);
    if units.is_dir() {
        fs::remove_dir_all(&units).with_context(|| format!("remove {}", units.display()))?;
    }
    Ok(true)
}

fn write_files(dir: &Path, split: &ViewSplit, code: &str) -> Result<()> {
    fs::create_dir_all(dir.join(VIEW_UNITS_DIR))
        .with_context(|| format!("create {}", dir.display()))?;
    for (name, text) in split.files(code) {
        let path = dir.join(&name);
        fs::write(&path, text).with_context(|| format!("write {}", path.display()))?;
    }
    Ok(())
}

fn same_dir(left: &Path, right: Option<&Path>) -> bool {
    let Some(right) = right else {
        return false;
    };
    match (left.canonicalize(), right.canonicalize()) {
        (Ok(left), Ok(right)) => left == right,
        _ => left == right,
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
    if same_dir(dir, args.output.as_deref()) || crate::is_protected_dir(dir)? {
        writeln!(
            err,
            "error: refusing to write the view split into {shown} (the output directory, current directory, filesystem root, or the home directory)"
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
    let Some(split) = ViewSplit::of(&code, &label) else {
        writeln!(
            err,
            "warning: no view split: no runtime, module table or top-level statements to cut the output at"
        )
        .context(STDERR)?;
        return Ok(false);
    };
    if !clear(dir, args.force)? {
        writeln!(err, "error: {shown} is not empty (use --force)").context(STDERR)?;
        return Ok(true);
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
