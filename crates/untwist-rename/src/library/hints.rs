use std::collections::BTreeSet;

const NODE_MODULES: &str = "node_modules/";
const BANNER: &str = "/*!";
const MAX_PART: usize = 64;

fn plain(part: &str) -> bool {
    !part.is_empty()
        && part.len() <= MAX_PART
        && !part.starts_with('.')
        && part.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"-._".contains(&byte)
        })
}

fn valid(name: &str) -> bool {
    match name.split_once('/') {
        Some((scope, rest)) => scope.starts_with('@') && plain(&scope[1..]) && plain(rest),
        None => plain(name),
    }
}

fn path_names(text: &str, names: &mut BTreeSet<String>) {
    for (at, _) in text.match_indices(NODE_MODULES) {
        let rest = &text[at + NODE_MODULES.len()..];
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
}

fn banner_names(text: &str, names: &mut BTreeSet<String>) {
    for (at, _) in text.match_indices(BANNER) {
        let rest = text[at + BANNER.len()..].trim_start();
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
}

pub fn package_hints(text: &str) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    path_names(text, &mut names);
    banner_names(text, &mut names);
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hints_come_from_node_modules_paths_and_license_banners() {
        let text = "/*! jQuery v3.7.1 | (c) */\n\"./node_modules/@vue/shared/dist/x.js\"\n// node_modules/lodash/lodash.js\n/*! not-a-version here */";
        let names: Vec<String> = package_hints(text).into_iter().collect();
        assert_eq!(names, ["@vue/shared", "jquery", "lodash"]);
    }

    #[test]
    fn a_path_that_is_not_a_package_name_gives_no_hint() {
        let text = "\"node_modules/.bin/x\" \"node_modules/Upper/x.js\" \"node_modules/@scope\"";
        assert!(package_hints(text).is_empty());
    }
}
