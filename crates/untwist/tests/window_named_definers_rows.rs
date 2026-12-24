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
    "Object.defineProperties(SRC, { a: { value: 1 }, \"JSON\": { get: () => (FAKE), configurable: true } });",
    "Object.defineProperties(SRC, { [\"JSON\"]: { value: FAKE, configurable: true } });",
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

fn page_orders(write: &str) -> Vec<Vec<String>> {
    let later = format!("listen(() => {{ {OUT} }});");
    let dispatch = "dispatch();".to_string();
    let write = written(write, UNPLACED);
    let write_later = format!("listen(() => {{ {write} }});");
    let out = OUT.to_string();
    vec![
        vec![write.clone(), out.clone()],
        vec![out.clone(), write.clone(), out.clone()],
        vec![later.clone(), write.clone(), dispatch.clone()],
        vec![format!("{later} {OUT}"), format!("{write} dispatch();")],
        vec![write_later.clone(), dispatch.clone(), out],
        vec![later, write_later, dispatch.clone(), dispatch],
    ]
}

#[test]
fn a_built_in_named_by_a_definer_is_not_folded_in_any_order_of_scripts() {
    let rows: Vec<Vec<String>> = NAMED.iter().flat_map(|write| page_orders(write)).collect();
    assert_none_throws(&rows);
    assert_same(&rows);
}

const ONE_NAME: [&str; 5] = [
    "Object.assign(lib.thing, { JSON: FAKE });",
    "Object.assign(lib.thing, { title: 1 }, { \"JSON\": FAKE, Date: 1 });",
    "const w = lib.thing; Object.assign(w, { JSON: FAKE });",
    "Object.assign(last, { JSON: FAKE });",
    "Object.defineProperties(lib.thing, { JSON: { value: FAKE } });",
];

#[test]
fn a_definer_in_one_script_blocks_only_the_names_it_writes_in_the_others() {
    let read = format!("console.log(\"a\".concat(\"b\"), Math.pow(2, 3)); {OUT}");
    for write in ONE_NAME {
        let write = write.replace("FAKE", FAKE);
        for scripts in [[write.clone(), read.clone()], [read.clone(), write.clone()]] {
            let code = outputs(&scripts).concat();
            assert!(code.contains("console.log(`ab`, 8)"), "{write}\n{code}");
            assert!(code.contains("JSON.parse("), "{write}\n{code}");
        }
    }
}

const NOT_ONLY_NAMES: [&str; 11] = [
    "Object.assign(lib.thing, { Date: 1, ...props });",
    "Object.assign(lib.thing, { Date: 1 }, props);",
    "Object.assign(lib.thing, { Date: 1, [name]: 1 });",
    "Object.assign(lib.thing, { Date: 1, __proto__: props });",
    "Object.assign(lib.thing, { get Date() { return 1; } });",
    "Object.assign(lib.thing, { Date: 1, prototype: 1 });",
    "Object.assign(lib.thing, { Date: 1, constructor: 1 });",
    "Object.assign(lib.prototype, { Date: 1 });",
    "Object.defineProperties(lib.thing, { Date: descriptor });",
    "Object.defineProperties(lib.thing, { Date: { ...descriptor } });",
    "Object.assign = lib.assign; Object.assign(lib.thing, { Date: 1 });",
];

#[test]
fn a_definer_that_may_write_more_than_its_names_blocks_every_built_in() {
    for write in NOT_ONLY_NAMES {
        assert!(!folds(&[write, OUT]), "{write}");
        assert!(!folds(&[OUT, write]), "{write}");
    }
}
