use super::{Draft, ViewSplit, ViewUnit};

pub const INDEX_JSON: &str = "index.json";
pub const INDEX_MD: &str = "index.md";
pub const UNITS_DIR: &str = "units";
const SLUG_MAX: usize = 40;
const MIN_DIGITS: usize = 3;
const MIN_SLUG_WORD: usize = 3;
const VIEW_ONLY: &str = "view only, does not run";

fn slug_part(text: &str) -> String {
    let mut out = String::new();
    for character in text.chars() {
        let kept = character.is_ascii_alphanumeric() || matches!(character, '.' | '_' | '-');
        match (kept, out.ends_with('-')) {
            (true, _) => out.push(character),
            (false, false) => out.push('-'),
            (false, true) => {}
        }
        if out.len() >= SLUG_MAX {
            break;
        }
    }
    out.trim_matches(|character| character == '-' || character == '.')
        .to_string()
}

fn readable_name(name: &str) -> Option<String> {
    let slug = slug_part(name);
    let letters = slug.chars().filter(char::is_ascii_alphanumeric).count();
    (letters >= MIN_SLUG_WORD).then_some(slug)
}

pub(super) fn unit_file(index: usize, count: usize, draft: &Draft) -> String {
    let digits = count.to_string().len().max(MIN_DIGITS);
    let package = draft
        .library
        .as_ref()
        .map(|library| slug_part(&library.package));
    let details: Vec<String> = match (draft.id.as_deref().map(slug_part), package) {
        (None, None) => draft
            .name
            .as_deref()
            .and_then(readable_name)
            .into_iter()
            .collect(),
        (id, package) => id.into_iter().chain(package).collect(),
    };
    let mut slug = draft.kind.as_str().to_string();
    for detail in details.iter().filter(|detail| !detail.is_empty()) {
        slug.push('-');
        slug.push_str(detail);
    }
    format!("{UNITS_DIR}/{index:0digits$}-{slug}.js")
}

fn one_line(text: &str) -> String {
    text.chars()
        .flat_map(|character| match character {
            '\n' => "\\n".chars().collect::<Vec<_>>(),
            '\r' => "\\r".chars().collect(),
            '\u{2028}' => "\\u2028".chars().collect(),
            '\u{2029}' => "\\u2029".chars().collect(),
            other if other.is_control() => Vec::new(),
            other => vec![other],
        })
        .collect()
}

fn what(unit: &ViewUnit) -> String {
    let mut text = unit.kind.as_str().to_string();
    if let Some(id) = &unit.id {
        text.push_str(&format!(" {id}"));
    }
    if let Some(name) = &unit.name {
        text.push_str(&format!(" ({name})"));
    }
    text
}

fn origin_text(unit: &ViewUnit) -> String {
    match (&unit.library, unit.origin) {
        (Some(library), _) => {
            let mut text = format!("library {} {}", library.package, library.range);
            if let Some(file) = &library.file {
                text.push_str(&format!(" {file}"));
            }
            let noun = match library.functions {
                1 => "function",
                _ => "functions",
            };
            text.push_str(&format!(
                " ({} matched {noun}, {}% of the bytes)",
                library.functions, library.coverage_percent
            ));
            text
        }
        (None, origin) => origin.as_str().to_string(),
    }
}

pub fn banner(split: &ViewSplit, unit: &ViewUnit) -> String {
    one_line(&format!(
        "// untwist view-split {}/{} | {} | {} | {} lines {}-{} | {VIEW_ONLY}",
        unit.index,
        split.units.len(),
        what(unit),
        origin_text(unit),
        split.output,
        unit.start_line,
        unit.end_line,
    ))
}

fn md_cell(text: &str) -> String {
    let cleaned: String = one_line(text)
        .chars()
        .filter(|character| *character != '`')
        .collect();
    match cleaned.is_empty() {
        true => String::new(),
        false => format!("`{}`", cleaned.replace('|', "\\|")),
    }
}

fn index_md(split: &ViewSplit) -> String {
    let mut text = format!(
        "# View split of {}\n\nView only: each unit is lines of {} cut out as they are, so the \
         unit files do not run on their own. Run {} itself.\n\nShape: {}. {} lines, {} units: {} \
         library, {} unmatched (the program's own code or a library the collection does not \
         know).\n\n| # | lines | kind | id | name | origin | file |\n|---|---|---|---|---|---|---|\n",
        md_cell(&split.output),
        md_cell(&split.output),
        md_cell(&split.output),
        split.shape,
        split.lines,
        split.units.len(),
        split.library_units,
        split.unmatched_units,
    );
    for unit in &split.units {
        text.push_str(&format!(
            "| {} | {}-{} | {} | {} | {} | {} | [{}]({}) |\n",
            unit.index,
            unit.start_line,
            unit.end_line,
            unit.kind.as_str(),
            unit.id.as_deref().map(md_cell).unwrap_or_default(),
            unit.name.as_deref().map(md_cell).unwrap_or_default(),
            md_cell(&origin_text(unit)),
            unit.file,
            unit.file,
        ));
    }
    text
}

fn unit_text(split: &ViewSplit, unit: &ViewUnit, code: &str) -> String {
    let body = code.get(unit.start_byte..unit.end_byte).unwrap_or_default();
    let mut text = banner(split, unit);
    text.push('\n');
    text.push_str(body);
    if !text.ends_with('\n') {
        text.push('\n');
    }
    text
}

pub(super) fn all(split: &ViewSplit, code: &str) -> Vec<(String, String)> {
    let mut out = Vec::with_capacity(split.units.len() + 2);
    let json = serde_json::to_string_pretty(split).unwrap_or_default();
    out.push((INDEX_JSON.to_string(), json + "\n"));
    out.push((INDEX_MD.to_string(), index_md(split)));
    for unit in &split.units {
        out.push((unit.file.clone(), unit_text(split, unit, code)));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::slug_part;

    #[test]
    fn a_slug_keeps_only_safe_characters() {
        assert_eq!(slug_part("../@babel/runtime"), "babel-runtime");
        assert_eq!(slug_part("iïiìîîî"), "i-i");
        assert_eq!(slug_part("src/a b.js"), "src-a-b.js");
    }
}
