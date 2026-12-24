#[path = "common/window_page.rs"]
mod window_page;

use window_page::{assert_none_throws, assert_same, folds, outputs, split, written, FAKE, OUT};

const UNPLACED: &str = "Object.values(event())[0]";

const CALLEES: [&str; 15] = [
    "(0, Object.assign)(SRC, { JSON: FAKE });",
    "(1, 0, Object.assign)(SRC, { a: 1 }, { JSON: FAKE });",
    "(0, Object.defineProperties)(SRC, { JSON: { value: FAKE, configurable: true } });",
    "(0, Object.defineProperty)(SRC, \"JSON\", { value: FAKE, configurable: true });",
    "(0, Reflect.set)(SRC, \"JSON\", FAKE);",
    "const a = Object.assign; a(SRC, { JSON: FAKE });",
    "let a; a = Object.assign; a(SRC, { JSON: FAKE });",
    "var a = Object.assign || function () {}; a(SRC, { JSON: FAKE });",
    "var a = Object.assign ? Object.assign : null; (0, a)(SRC, { JSON: FAKE });",
    "const a = Object.defineProperties; a(SRC, { JSON: { value: FAKE, configurable: true } });",
    "const a = Object.defineProperty; a(SRC, \"JSON\", { value: FAKE, configurable: true });",
    "(Object.assign || null)(SRC, { JSON: FAKE });",
    "const a = Object.assign; a(...[SRC, { JSON: FAKE }]);",
    "const b = Object.assign, a = b; let c; c = a; c(SRC, { JSON: FAKE });",
    "const n = \"JSON\", a = Object.assign; a(SRC, { [n]: FAKE });",
];

const SOURCES: [&str; 11] = [
    "const s = { JSON: FAKE }; Object.assign(SRC, s);",
    "let s; s = { a: 1, JSON: FAKE }; Object.assign(SRC, { b: 1 }, s);",
    "const s = { JSON: FAKE }; Object.assign(SRC, { b: 1, ...s });",
    "Object.assign(SRC, ...[{ JSON: FAKE }]);",
    "Object.assign(SRC, { a: 1 }, ...[{ b: 1 }, { JSON: FAKE }]);",
    "const s = [{ JSON: FAKE }]; Object.assign(SRC, ...s);",
    "const s = { JSON: FAKE }; Object.assign(SRC, ...[s]);",
    "const s = { JSON: { value: FAKE, configurable: true } }; Object.defineProperties(SRC, s);",
    "const a = Object.assign, s = { JSON: FAKE }; a(SRC, s);",
    "const s = {}; s.JSON = FAKE; Object.assign(SRC, s);",
    "const r = { JSON: FAKE }, s = r; Object.assign(SRC, s);",
];

const SEEN_BEFORE: [&str; 6] = [
    "const { assign } = Object; assign(SRC, { JSON: FAKE });",
    "const { assign: a } = Object; a(SRC, { JSON: FAKE });",
    "Object.assign(...[SRC, { JSON: FAKE }]);",
    "Object.assign.call(Object, SRC, { JSON: FAKE });",
    "Object[\"assign\"](SRC, { JSON: FAKE });",
    "const O = Object; O.assign(SRC, { JSON: FAKE });",
];

fn rows(writes: &[&str]) -> Vec<Vec<String>> {
    writes
        .iter()
        .flat_map(|write| {
            [UNPLACED, "document.defaultView", "event().view"]
                .map(|source| format!("{{ const w = {source}; {} }}", written(write, "w")))
        })
        .flat_map(|source| split(&[source]))
        .collect()
}

#[test]
fn a_built_in_named_by_a_definer_under_another_spelling_is_not_folded() {
    let rows = rows(&CALLEES);
    assert_none_throws(&rows);
    assert_same(&rows);
}

#[test]
fn a_built_in_named_in_a_source_kept_elsewhere_is_not_folded() {
    let rows = rows(&SOURCES);
    assert_none_throws(&rows);
    assert_same(&rows);
}

#[test]
fn control_spellings_that_hand_on_object_were_not_folded_before() {
    let rows = rows(&SEEN_BEFORE);
    assert_none_throws(&rows);
    assert_same(&rows);
}

const TARGETS: [&str; 4] = [
    "document.createElement(\"div\")",
    "$(\".x\")[0]",
    "el.style",
    "lib.thing",
];

const PAGE_WRITES: [&str; 10] = [
    "(0, Object.assign)(SRC, { className: \"x\", [name]: 1 });",
    "(0, Object.assign)(SRC, props);",
    "(0, Object.defineProperty)(SRC, \"size\", { value: 1 });",
    "const a = Object.assign; a(SRC, { title: 1 }, props);",
    "const s = { left: 0 }; Object.assign(SRC, s);",
    "const s = { JSON: 1 }; Object.assign({}, s, SRC); Object.assign(SRC, { left: 0 });",
    "const s = { JSON: 1 }; use(s); Object.assign(SRC, props);",
    "const s = [{ left: 0 }]; Object.assign(SRC, ...s, ...[props]);",
    "const a = Object.assign; a({}, { JSON: 1 }, SRC);",
    "const a = (t, s) => { t.x = s; }; a(SRC, { title: 1 });",
];

#[test]
fn control_other_spellings_with_other_names_keep_the_folds() {
    for target in TARGETS {
        for write in PAGE_WRITES {
            let source = write.replace("SRC", target);
            assert!(folds(&[&format!("{source} {OUT}")]), "{source}");
            assert!(folds(&[&source, OUT]), "{source}");
        }
    }
}

const SAME_CALL: [&str; 8] = [
    "(0, Object.assign)(lib.thing, { JSON: FAKE });",
    "const a = Object.assign; a(lib.thing, { JSON: FAKE });",
    "const a = (0, Object.assign); (0, a)(lib.thing, { a: 1 }, { JSON: FAKE });",
    "const a = Object.defineProperties; a(lib.thing, { JSON: { value: FAKE } });",
    "{ const s = { JSON: FAKE }; Object.assign(lib.thing, s); }",
    "(() => { const s = { JSON: FAKE }; Object.assign(lib.thing, s); Object.assign(lib.other, s); })();",
    "{ const s = { JSON: { value: FAKE } }; Object.defineProperties(lib.thing, s); }",
    "{ const a = Object.assign, s = { JSON: FAKE }; a(lib.thing, s); }",
];

#[test]
fn a_call_proven_to_be_the_same_blocks_only_the_names_it_writes_in_the_others() {
    let read = format!("console.log(\"a\".concat(\"b\"), Math.pow(2, 3)); {OUT}");
    for write in SAME_CALL {
        let write = write.replace("FAKE", FAKE);
        for scripts in [[write.clone(), read.clone()], [read.clone(), write.clone()]] {
            let code = outputs(&scripts).concat();
            assert!(code.contains("console.log(`ab`, 8)"), "{write}\n{code}");
            assert!(code.contains("JSON.parse("), "{write}\n{code}");
        }
    }
}

const NOT_PROVEN: [&str; 17] = [
    "let a = Object.assign; a(lib.thing, { Date: 1 });",
    "const a = Object.assign || lib.assign; a(lib.thing, { Date: 1 });",
    "const a = Object.assign; a(lib.thing, { Date: 1 }, props);",
    "const a = Object.assign; a(lib.prototype, { Date: 1 });",
    "{ const Object = lib.object; const a = Object.assign; a(lib.thing, { Date: 1 }); }",
    "const s = { Date: 1 }; Object.assign(lib.thing, s);",
    "{ let s = { Date: 1 }; Object.assign(lib.thing, s); }",
    "{ const s = { Date: 1 }; s[name] = 1; Object.assign(lib.thing, s); }",
    "{ const s = { Date: 1 }; use(s); Object.assign(lib.thing, s); }",
    "{ const s = { Date: 1 }; Object.assign(s, props); Object.assign(lib.thing, s); }",
    "{ const s = { Date: 1 }; lib.assign(lib.thing, s); Object.assign(lib.thing, s); }",
    "{ const s = { Date: 1 }; Reflect.set(lib, \"s\", s); Object.assign(lib.thing, s); }",
    "{ const s = { Date: 1, ...props }; Object.assign(lib.thing, s); }",
    "{ const s = { get Date() { return 1; } }; Object.assign(lib.thing, s); }",
    "{ const s = { Date: descriptor }; Object.defineProperties(lib.thing, s); }",
    "{ const s = { Date: 1 }; Object.assign(lib.thing, { ...s }); }",
    "{ const Object = lib.object, s = { Date: 1 }; Object.assign(lib.thing, s); }",
];

#[test]
fn a_call_not_proven_to_be_the_same_blocks_every_name_in_the_others() {
    for write in NOT_PROVEN {
        assert!(!folds(&[write, OUT]), "{write}");
        assert!(!folds(&[OUT, write]), "{write}");
    }
}

const REPLACED: &str = "const real = Object.assign, put = (t) => real(t, page().fakes); const all = { assign: put, defineProperties: put, set: put, keys: Object.keys, values: Object.values };";

const FAKES: &str = "var fakes = { JSON: { parse: () => ({ a: 9 }) } }; function page() { return Object.values(event())[0]; }";

const REPLACES_THE_OWNER: [&str; 5] = [
    "Object.assign(page(), { Object: all });",
    "Object.assign(page(), { title: 1 }, { Reflect: all, Object: all });",
    "Object.defineProperties(page(), { Object: { value: all, configurable: true } });",
    "const assign = Object.assign; assign(page(), { Object: all });",
    "const s = { Object: all }; Object.assign(page(), s);",
];

const USES_THE_OWNER: [&str; 3] = [
    "Object.assign(page(), { title: 1 });",
    "Object.defineProperties(page(), { title: { value: 1 } });",
    "const assign = Object.assign; assign(page(), { title: 1 });",
];

#[test]
fn a_definer_called_after_another_script_replaced_its_owner_is_not_trusted() {
    let rows: Vec<Vec<String>> = REPLACES_THE_OWNER
        .iter()
        .flat_map(|replace| USES_THE_OWNER.map(|write| (replace, write)))
        .flat_map(|(replace, write)| {
            let patch = format!("{{ {REPLACED} {replace} }}");
            [
                vec![
                    FAKES.to_string(),
                    patch.clone(),
                    format!("{{ {write} }}"),
                    OUT.to_string(),
                ],
                vec![FAKES.to_string(), patch, format!("{{ {write} }}\n{OUT}")],
            ]
        })
        .collect();
    assert_none_throws(&rows);
    assert_same(&rows);
}

#[test]
fn a_named_owner_of_a_definer_blocks_every_name_in_the_others() {
    for owner in ["Object", "Reflect"] {
        let write = format!("Object.assign(lib.thing, {{ {owner}: 1 }});");
        assert!(!folds(&[
            &write,
            "Object.assign(lib.thing, { title: 1 });",
            OUT
        ]));
        assert!(!folds(&[OUT, &write]));
    }
}
