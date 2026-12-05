type Table = &'static [(&'static str, &'static str)];

const CATALOGUES: &[(&str, Table)] = &[
    ("pipeline", untwist::PIPELINE_NOTES),
    ("deobfuscate", untwist_deobfuscate::notes::ALL_NOTES),
    ("deobfuscate", untwist_deobfuscate::notes::GUARD_NOTES),
    ("layers", untwist_deobfuscate::layers::notes::LAYER_NOTES),
    ("jsx", untwist_jsx::notes::ALL_NOTES),
    ("jsx", untwist_jsx::notes::GUARD_NOTES),
    ("unminify", untwist_unminify::notes::ALL_NOTES),
    ("unpack", untwist_unpack::notes::ALL_NOTES),
];

pub const REFERENCE: &str =
    "https://github.com/Sorte1/untwist/blob/main/docs/guarantees.md#notes-and-refusals";
const MIN_FRAGMENT: usize = 10;
const MAX_LISTED: usize = 400;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    pub code: &'static str,
    pub stage: &'static str,
    pub text: &'static str,
}

fn entries() -> impl Iterator<Item = Entry> {
    CATALOGUES.iter().flat_map(|(stage, table)| {
        table.iter().map(move |(code, text)| Entry {
            code,
            stage,
            text: text.trim(),
        })
    })
}

pub fn by_code(code: &str) -> Option<Entry> {
    let wanted = code.trim().trim_matches('`');
    entries().find(|entry| entry.code.eq_ignore_ascii_case(wanted))
}

pub fn of_note(note: &str) -> Option<Entry> {
    let message = note.split_once(": ").map_or(note, |(_, rest)| rest);
    let starts = entries()
        .filter(|entry| !entry.text.is_empty() && message.starts_with(entry.text))
        .max_by_key(|entry| entry.text.len());
    starts.or_else(|| {
        entries()
            .filter(|entry| entry.text.len() >= MIN_FRAGMENT && message.contains(entry.text))
            .max_by_key(|entry| entry.text.len())
    })
}

fn is_code(text: &str) -> bool {
    !text.is_empty()
        && text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        && text.contains('_')
}

fn described(entry: Entry) -> String {
    format!(
        "{} ({} stage): the note text contains \"{}\"",
        entry.code,
        entry.stage,
        super::reader::clean(entry.text)
    )
}

pub fn explain(query: &str) -> String {
    let query = query.trim();
    if is_code(query) {
        return match by_code(query) {
            Some(entry) => described(entry),
            None => format!(
                "{}: not a note code untwist knows; call explain with no queries to list them",
                super::reader::clean(query)
            ),
        };
    }
    match of_note(query) {
        Some(entry) => format!("note matches {}", described(entry)),
        None => format!(
            "no catalogued note matches {:?}",
            super::reader::clean(&query.chars().take(120).collect::<String>())
        ),
    }
}

pub fn listing(filter: Option<&str>) -> String {
    let filter = filter.map(str::to_ascii_uppercase);
    let mut codes: Vec<&str> = entries()
        .map(|entry| entry.code)
        .filter(|code| filter.as_deref().is_none_or(|filter| code.contains(filter)))
        .collect();
    codes.sort_unstable();
    codes.dedup();
    let total = codes.len();
    let shown: Vec<&str> = codes.into_iter().take(MAX_LISTED).collect();
    let mut text = format!(
        "{total} note codes{}; pass one or more to explain, or paste a note line:\n",
        filter.map_or(String::new(), |filter| format!(" containing {filter}"))
    );
    text.push_str(&shown.join(", "));
    if total > shown.len() {
        text.push_str(&format!(
            "\n({} more; narrow with filter)",
            total - shown.len()
        ));
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_catalogue_entry_is_found_by_its_code() {
        let all: Vec<Entry> = entries().collect();
        assert!(all.len() > 100, "{}", all.len());
        for entry in all {
            assert_eq!(
                by_code(entry.code).map(|found| found.code),
                Some(entry.code)
            );
        }
    }

    #[test]
    fn a_code_is_explained_with_its_stage_and_text() {
        let text = explain("STRING_ARRAY_FOUND");
        assert!(
            text.starts_with("STRING_ARRAY_FOUND (deobfuscate stage)"),
            "{text}"
        );
        assert!(text.contains("string array found:"), "{text}");
        assert!(explain("string_array_found").starts_with("STRING_ARRAY_FOUND"));
        assert!(explain("NOT_A_REAL_CODE").contains("not a note code"));
    }

    #[test]
    fn a_note_line_is_matched_to_its_code() {
        let line = "string-array: string array found: 12 entries";
        assert_eq!(
            of_note(line).map(|entry| entry.code),
            Some("STRING_ARRAY_FOUND")
        );
        let text = explain(line);
        assert!(
            text.starts_with("note matches STRING_ARRAY_FOUND"),
            "{text}"
        );
        assert!(explain("something else entirely").starts_with("no catalogued note"));
    }

    #[test]
    fn the_listing_can_be_narrowed() {
        let all = listing(None);
        assert!(all.contains("STRING_ARRAY_FOUND"), "{all}");
        let narrowed = listing(Some("budget"));
        assert!(narrowed.contains("BUDGET_MEMORY_REACHED"), "{narrowed}");
        assert!(!narrowed.contains("STRING_ARRAY_FOUND"), "{narrowed}");
    }
}
