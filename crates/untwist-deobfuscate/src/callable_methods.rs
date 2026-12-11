#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Text,
    List,
}

const TEXT_TO_TEXT: [&str; 18] = [
    "charAt",
    "concat",
    "normalize",
    "padEnd",
    "padStart",
    "repeat",
    "replace",
    "replaceAll",
    "slice",
    "substr",
    "substring",
    "toLowerCase",
    "toString",
    "toUpperCase",
    "trim",
    "trimEnd",
    "trimStart",
    "valueOf",
];
const TEXT_TO_LIST: [&str; 2] = ["match", "split"];
const TEXT_OTHER: [&str; 11] = [
    "at",
    "charCodeAt",
    "codePointAt",
    "endsWith",
    "includes",
    "indexOf",
    "lastIndexOf",
    "localeCompare",
    "matchAll",
    "search",
    "startsWith",
];
const LIST_TO_LIST: [&str; 10] = [
    "concat", "fill", "filter", "flat", "flatMap", "map", "reverse", "slice", "sort", "splice",
];
const LIST_TO_TEXT: [&str; 1] = ["join"];
const LIST_OTHER: [&str; 12] = [
    "at",
    "every",
    "find",
    "findIndex",
    "forEach",
    "includes",
    "indexOf",
    "lastIndexOf",
    "reduce",
    "reduceRight",
    "some",
    "push",
];

const DELEGATING: [&str; 4] = ["match", "replace", "replaceAll", "split"];

pub(crate) fn delegates(method: &str) -> bool {
    DELEGATING.contains(&method)
}

pub(crate) fn has(kind: Kind, method: &str) -> bool {
    let lists: [&[&str]; 3] = match kind {
        Kind::Text => [&TEXT_TO_TEXT, &TEXT_TO_LIST, &TEXT_OTHER],
        Kind::List => [&LIST_TO_LIST, &LIST_TO_TEXT, &LIST_OTHER],
    };
    lists.iter().any(|list| list.contains(&method))
}

pub(crate) fn result(kind: Kind, method: &str) -> Option<Kind> {
    let (to_text, to_list): (&[&str], &[&str]) = match kind {
        Kind::Text => (&TEXT_TO_TEXT, &TEXT_TO_LIST),
        Kind::List => (&LIST_TO_TEXT, &LIST_TO_LIST),
    };
    if to_text.contains(&method) {
        return Some(Kind::Text);
    }
    to_list.contains(&method).then_some(Kind::List)
}
