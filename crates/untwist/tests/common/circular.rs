use std::path::Path;

use untwist::{Options, Pipeline};
use untwist_testing::node::run;

pub const IMPORT: &str = "import { other } from \"./partner.mjs\";\n";
pub const PARTNER: &str = r#"import { show } from "./main.mjs";
let seen;
try { seen = show(1); } catch (e) { seen = `${e.name}: ${e.message}`; }
console.log("early", seen);
export const other = "partner";
"#;
pub const QUIET_PARTNER: &str = "export const other = \"partner\";\n";
const ARRAY_ROWS: &str = include_str!("../data/early_array_read_rows.txt");
const ROWS: &str = include_str!("../data/early_object_read_rows.txt");

pub fn lane(source: &str, unsafe_transforms: bool) -> String {
    Pipeline::new(Options {
        unsafe_transforms,
        ..Options::default()
    })
    .run(source)
    .code()
    .to_string()
}

pub fn printed(node: &Path, main: &str, others: &[(&str, &str)]) -> String {
    let dir = tempfile::tempdir().unwrap();
    for (name, text) in others {
        std::fs::write(dir.path().join(name), text).unwrap();
    }
    let path = dir.path().join("main.mjs");
    std::fs::write(&path, main).unwrap();
    let seen = run(node, &path).unwrap().expect("the program finishes");
    assert_eq!(seen.exit, Some(0), "{main}\n{}", seen.stderr);
    seen.stdout
}

pub fn rows(prefix: &str) -> Vec<(&'static str, String)> {
    ROWS.lines()
        .filter_map(|line| line.split_once('|'))
        .filter(|(label, _)| label.starts_with(prefix))
        .map(|(label, program)| (label, format!("{program}\n{IMPORT}")))
        .collect()
}

pub fn array_rows() -> Vec<(&'static str, &'static str)> {
    ARRAY_ROWS
        .lines()
        .filter_map(|line| line.split_once('|'))
        .collect()
}

pub fn runs_like_the_input(node: &Path, source: &str, unsafe_transforms: bool) -> bool {
    let circular = [("partner.mjs", PARTNER)];
    let code = lane(source, unsafe_transforms);
    printed(node, &code, &circular) == printed(node, source, &circular)
}
