use std::collections::BTreeSet;

const GUARANTEES: &str = include_str!("../../../docs/guarantees.md");
const README: &str = include_str!("../../../README.md");
const REFERENCE: &str = "## Notes and refusals";

type Table = &'static [(&'static str, &'static str)];

const CATALOGUES: &[Table] = &[
    untwist::PIPELINE_NOTES,
    untwist_deobfuscate::layers::notes::LAYER_NOTES,
    untwist_deobfuscate::notes::ALL_NOTES,
    untwist_deobfuscate::notes::GUARD_NOTES,
    untwist_jsx::notes::ALL_NOTES,
    untwist_jsx::notes::GUARD_NOTES,
    untwist_unminify::notes::ALL_NOTES,
    untwist_unpack::notes::ALL_NOTES,
];

fn is_code(text: &str) -> bool {
    !text.is_empty()
        && text
            .bytes()
            .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit() || byte == b'_')
}

fn entry_codes(line: &str) -> Option<Vec<&str>> {
    let (head, _) = line.strip_prefix("- ")?.split_once(':')?;
    let codes: Vec<&str> = head
        .split(", ")
        .map(|part| part.strip_prefix('`')?.strip_suffix('`'))
        .collect::<Option<_>>()?;
    codes.iter().all(|code| is_code(code)).then_some(codes)
}

fn documented() -> Vec<&'static str> {
    let start = GUARANTEES
        .find(REFERENCE)
        .expect("docs/guarantees.md has a notes reference");
    GUARANTEES[start..]
        .lines()
        .filter_map(entry_codes)
        .flatten()
        .collect()
}

fn catalogued() -> BTreeSet<&'static str> {
    CATALOGUES
        .iter()
        .flat_map(|table| table.iter().map(|(name, _)| *name))
        .collect()
}

#[test]
fn every_catalogued_note_is_in_the_guarantees_reference() {
    let documented: BTreeSet<&str> = documented().into_iter().collect();
    let missing: Vec<&str> = catalogued()
        .into_iter()
        .filter(|code| !documented.contains(code))
        .collect();
    assert!(
        missing.is_empty(),
        "add these to docs/guarantees.md: {missing:?}"
    );
}

#[test]
fn every_code_in_the_guarantees_reference_is_catalogued() {
    let catalogued = catalogued();
    let unknown: Vec<&str> = documented()
        .into_iter()
        .filter(|code| !catalogued.contains(code))
        .collect();
    assert!(unknown.is_empty(), "not a catalogued note: {unknown:?}");
}

#[test]
fn each_code_is_documented_once() {
    let mut seen = BTreeSet::new();
    let repeated: Vec<&str> = documented()
        .into_iter()
        .filter(|code| !seen.insert(*code))
        .collect();
    assert!(repeated.is_empty(), "documented twice: {repeated:?}");
}

#[test]
fn catalogue_names_do_not_collide_across_crates() {
    let total: usize = CATALOGUES.iter().map(|table| table.len()).sum();
    assert_eq!(catalogued().len(), total);
}

#[test]
fn the_readme_links_the_guarantees() {
    assert!(README.contains("](docs/guarantees.md)"));
}
