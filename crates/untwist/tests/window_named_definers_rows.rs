#[path = "common/window_page.rs"]
mod window_page;

use window_page::{assert_none_throws, assert_same, folds, outputs, split, written, FAKE, OUT};

const UNPLACED: &str = "Object.values(event())[0]";

const NAMED: [&str; 14] = [
    "Object.assign(SRC, { JSON: FAKE });",
    "Object.assign(SRC, { \"JSON\": FAKE });",
    "Object.assign(SRC, { [\"JSON\"]: FAKE });",
    "Object.assign(SRC, { get JSON() { return FAKE; } });",
    "Object.assign(SRC, { a: 1 }, { b: 2, JSON: FAKE });",
    "Object.assign(SRC, ({ JSON: FAKE }));",
    "Object.assign(SRC, SRC && { JSON: FAKE });",
    "Object.assign(SRC, SRC ? { JSON: FAKE } : {});",
    "Object.assign(SRC, { a: 1, ...{ JSON: FAKE } });",
    "Object.defineProperties(SRC, { JSON: { value: FAKE, configurable: true } });",
    "Object.defineProperties(SRC, { a: { value: 1 }, \"JSON\": { get: () => (FAKE) } });",
    "Object.defineProperties(SRC, { [\"JSON\"]: { value: FAKE } });",
    "globalThis.Object.assign(SRC, { JSON: FAKE });",
    "const key = \"JSON\"; Object.assign(SRC, { [key]: FAKE });",
];

const SEEN_BEFORE: [&str; 3] = [
    "SRC.JSON = FAKE;",
    "Object.defineProperty(SRC, \"JSON\", { value: FAKE, configurable: true });",
    "Reflect.set(SRC, \"JSON\", FAKE);",
];

fn rows(writes: &[&str]) -> Vec<Vec<String>> {
    writes
        .iter()
        .flat_map(|write| {
            let direct = written(write, UNPLACED);
            let kept = format!("const w = {UNPLACED}; {}", written(write, "w"));
            let within = format!(
                "(() => {{ let w; w = {UNPLACED}; {} }})();",
                written(write, "w")
            );
            [direct, kept, within]
        })
        .flat_map(|source| split(&[source]))
        .collect()
}

#[test]
fn a_built_in_named_in_an_object_given_to_a_definer_is_not_folded() {
    let rows = rows(&NAMED);
    assert_none_throws(&rows);
    assert_same(&rows);
}

#[test]
fn control_a_built_in_written_by_a_single_name_was_not_folded_before() {
    let rows = rows(&SEEN_BEFORE);
    assert_none_throws(&rows);
    assert_same(&rows);
}

const TARGETS: [&str; 5] = [
    "document.createElement(\"div\")",
    "box.closest(\"li\")",
    "$(\".x\")[0]",
    "el.style",
    "lib.thing",
];

const PAGE_WRITES: [&str; 8] = [
    "Object.assign(SRC, { className: \"x\", title: name });",
    "Object.assign(SRC, { [name]: 1 });",
    "Object.assign(SRC, props);",
    "Object.assign(SRC, { left: 0, ...props });",
    "Object.assign(SRC, { left: 0 }, props);",
    "Object.assign({}, SRC, { JSON: 1 });",
    "Object.assign({ a: 1 }, { JSON: 1 }, SRC);",
    "Object.defineProperties(SRC, { size: { value: 1 }, [name]: { value: 2 } });",
];

#[test]
fn control_other_names_and_a_new_target_keep_the_folds() {
    for target in TARGETS {
        for write in PAGE_WRITES {
            let source = write.replace("SRC", target);
            assert!(folds(&[&format!("{source} {OUT}")]), "{source}");
            assert!(folds(&[&source, OUT]), "{source}");
        }
    }
}

#[test]
fn a_named_built_in_blocks_only_that_name() {
    for write in ["w.JSON = FAKE;", "Object.assign(w, { JSON: FAKE });"] {
        let source = format!(
            "const w = lib.thing; {} console.log(Math.pow(2, 3)); {OUT}",
            write.replace("FAKE", FAKE)
        );
        let code = outputs(&[source]).concat();
        assert!(code.contains("console.log(8)"), "{code}");
        assert!(code.contains("JSON.parse("), "{code}");
    }
}
