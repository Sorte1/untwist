#[path = "common/window_page.rs"]
mod window_page;

use window_page::{assert_none_throws, assert_same, folds, split, written, HELPED, OUT};

const PATTERNS: [&str; 9] = [
    "({ defaultView: last } = document);",
    "({ \"defaultView\": last } = document);",
    "({ defaultView: last = 1 } = document);",
    "for ({ defaultView: last } of [document]);",
    "[{ defaultView: last }] = [document];",
    "({ a: { defaultView: last } } = { a: document });",
    "const key = \"defaultView\"; ({ [key]: last } = document);",
    "const key = \"defaultView\"; const { [key]: last } = document;",
    "const key = \"defaultView\"; let last; ({ [key]: last } = document);",
];

#[test]
fn a_window_a_pattern_hands_to_an_undeclared_name_is_seen() {
    let slots = ["box.w", "box[\"w\"]"].map(|slot| {
        format!(
            "const box = {{}}; ({{ defaultView: {slot} }} = document); {}",
            written(HELPED, "box.w")
        )
    });
    let rows: Vec<Vec<String>> = PATTERNS
        .iter()
        .map(|pattern| format!("{pattern} {}", written(HELPED, "last")))
        .chain(slots)
        .flat_map(|part| split(&[part]))
        .collect();
    assert_none_throws(&rows);
    assert_same(&rows);
}

#[test]
fn control_a_window_a_pattern_puts_in_a_declared_var_was_seen_before() {
    let pattern = "var last; ({ defaultView: last } = document);";
    let rows = split(&[format!("{pattern} {}", written(HELPED, "last"))]);
    assert_none_throws(&rows);
    assert_same(&rows);
}

#[test]
fn control_a_pattern_that_takes_no_window_keeps_the_folds() {
    let helper = "((o, k) => { o[k] = 1; })(box, name);";
    for pattern in [
        "({ title: last } = document);",
        "({ title: box.w } = document);",
        "let last; ({ defaultView: last } = document);",
    ] {
        let source = format!("const box = {{}}; {pattern} {helper} {OUT}");
        assert!(folds(&[&source]), "{source}");
    }
}
