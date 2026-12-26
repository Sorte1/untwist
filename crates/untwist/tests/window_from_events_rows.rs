#[path = "common/window_page.rs"]
mod window_page;

use window_page::{assert_none_throws, assert_same, folds, split, written, FAKE, HELPED, OUT};

const ROUTES: [&str; 20] = [
    "e.composedPath()[\"1\"]",
    "e.composedPath()[`1`]",
    "e.composedPath().find((x) => x === globalThis)",
    "e.composedPath().findLast((x) => x === globalThis)",
    "e.composedPath().filter((x) => x === globalThis)[0]",
    "e.composedPath().pop()",
    "e.composedPath().at(-1)",
    "e.composedPath().reverse().shift()",
    "e.composedPath().slice(-1)[0]",
    "e.composedPath().concat().pop()",
    "e.composedPath().splice(-1)[0]",
    "e.composedPath().toReversed()[0]",
    "e.composedPath().reduce((a, b) => b)",
    "e.composedPath().reduceRight((a) => a)",
    "e.composedPath().flat().pop()",
    "e.composedPath().map((x) => x)[1]",
    "e.composedPath().sort(() => 0)[1]",
    "e.composedPath().with(0, 1)[1]",
    "e[\"composed\" + \"Path\"]()[\"p\" + \"op\"]()",
    "[...e.composedPath().values()][1]",
];

const ALREADY_SEEN: [&str; 8] = [
    "(e.composedPath ? e.composedPath() : []).pop()",
    "(e.none || e.composedPath()).pop()",
    "((p) => p)(e.composedPath()).pop()",
    "Array.prototype.pop.call(e.composedPath())",
    "[].at.call(e.composedPath(), -1)",
    "e.composedPath()[1]",
    "e.composedPath().filter(Boolean)[1]",
    "Array.from(e.composedPath()).pop()",
];

const LISTS: [&str; 6] = [
    "const p = e.composedPath(); w = p.pop();",
    "let p; p = e.composedPath(); w = p.at(-1);",
    "const p = e.composedPath().map((x) => x); w = p[p.length - 1];",
    "e.composedPath().forEach((x) => { w = x; });",
    "const p = e.composedPath(); p.some((x) => { w = x; });",
    "let p, q, last; const take = () => { w = last; }; const cut = () => { last = q.pop(); }; const copy = () => { q = p.slice(); }; p = e.composedPath(); copy(); cut(); take();",
];

const DIRECT: [&str; 4] = [
    "for (const k of [\"JSON\"]) SRC[k] = FAKE;",
    "for (const k of [\"JSON\"]) Object.assign(SRC, { [k]: FAKE });",
    "for (const k of [\"JSON\"]) Object.defineProperty(SRC, k, { value: FAKE, configurable: true });",
    "for (const k of [\"JSON\"]) Reflect.set(SRC, k, FAKE);",
];

fn taken(routes: &[&str]) -> Vec<String> {
    routes.iter().map(|route| format!("w = {route};")).collect()
}

fn route_rows(takes: &[String]) -> Vec<Vec<String>> {
    takes
        .iter()
        .flat_map(|take| {
            DIRECT
                .iter()
                .chain([&HELPED])
                .map(move |write| (take, write))
        })
        .flat_map(|(take, write)| {
            let write = written(write, "w");
            let apart = split(&[
                format!("var w; listen((e) => {{ {take} }}); dispatch();"),
                write.clone(),
            ]);
            let within = split(&[format!(
                "listen((e) => {{ let w; {take} {write} }}); dispatch();"
            )]);
            [apart, within].concat()
        })
        .collect()
}

#[test]
fn a_window_taken_from_an_event_path_is_seen_by_a_computed_write() {
    let rows = route_rows(&taken(&ROUTES));
    assert_none_throws(&rows);
    assert_same(&rows);
}

#[test]
fn a_window_taken_from_a_kept_event_path_is_seen_by_a_computed_write() {
    let rows = route_rows(&LISTS.map(str::to_string));
    assert_none_throws(&rows);
    assert_same(&rows);
}

#[test]
fn control_an_index_or_a_copy_of_an_event_path_was_seen_before() {
    let rows = route_rows(&taken(&ALREADY_SEEN));
    assert_none_throws(&rows);
    assert_same(&rows);
}

const CALLBACK_METHODS: [&str; 11] = [
    "forEach",
    "map",
    "some",
    "every",
    "filter",
    "find",
    "findIndex",
    "findLast",
    "findLastIndex",
    "flatMap",
    "sort",
];

const LIST_CALLBACKS: [&str; 5] = [
    "forEach((x, i, all) => { w = all.pop(); })",
    "map((x, i, all) => { w = all.at(-1); })",
    "some(function (x, i, all) { w = all.slice(-1)[0]; })",
    "find((x, i, all) => { const kept = all; w = kept.pop(); })",
    "reduce((a, x, i, all) => { w = all.at(-1); }, 0)",
];

#[test]
fn a_window_taken_from_the_list_a_path_callback_gets_is_seen_by_a_computed_write() {
    let takes = LIST_CALLBACKS.map(|call| format!("e.composedPath().{call};"));
    let rows = route_rows(&takes);
    assert_none_throws(&rows);
    assert_same(&rows);
}

#[test]
fn a_window_a_path_callback_gets_is_seen_by_a_write_in_the_callback() {
    let rows: Vec<Vec<String>> = CALLBACK_METHODS
        .iter()
        .flat_map(|method| DIRECT.iter().map(move |write| (method, write)))
        .flat_map(|(method, write)| {
            let write = write.replace("SRC", "x").replace("FAKE", FAKE);
            split(&[format!(
                "listen((e) => {{ e.composedPath().{method}((x) => {{ {write} }}); }}); dispatch();"
            )])
        })
        .collect();
    assert_none_throws(&rows);
    assert_same(&rows);
}

const ELEMENTS: [&str; 10] = [
    "document.createElement(\"div\")",
    "document.querySelector(\"a\")",
    "box.closest(\"li\")",
    "canvas.getContext(\"2d\")",
    "$(\".x\")[0]",
    "getW()",
    "load().slice(1)",
    "list.find(isOpen)",
    "stack.pop()",
    "view.el()",
];

const PAGE_WRITES: [&str; 5] = [
    "SRC[name] = 1;",
    "const el = SRC; for (const k of flags) el[k] = true;",
    "const el = SRC; el[touch ? \"ontouchstart\" : \"onmousedown\"] = function () {};",
    "const el = SRC; Object.assign(el, { [name]: 1 }); document.body.append(el);",
    "const el = SRC; function set(k, v) { el[k] = v; } set(name, 1);",
];

#[test]
fn control_a_computed_write_to_an_element_or_a_call_result_keeps_the_folds() {
    for element in ELEMENTS {
        for write in PAGE_WRITES {
            let source = write.replace("SRC", element);
            assert!(folds(&[&format!("{source} {OUT}")]), "{source}");
            assert!(folds(&[&source, OUT]), "{source}");
        }
    }
}

const ORDINARY_READS: [&str; 15] = [
    "use(opts.path);",
    "use(opts.path.slice(1));",
    "const { path } = opts; use(path);",
    "cfg = { v: opts.path };",
    "const t = opts.path; use(t[0]);",
    "on((e) => { use(e.detail); });",
    "on((e) => { const { detail } = e; use(detail); });",
    "function g(e) { return e.detail; }",
    "on((e) => { if (!el.contains(e.relatedTarget)) use(e.relatedTarget); });",
    "on((e) => { const { relatedTarget } = e; use(relatedTarget); });",
    "on((e) => { if (e.composedPath().includes(box)) use(1); });",
    "on((e) => { use(e.composedPath().some((x) => x === box)); });",
    "on((e) => { use(e.composedPath().length); });",
    "on((e) => { use(e.composedPath()[0].closest(\"a\")); });",
    "on((e) => { use(e.composedPath().find(isOpen).getAttribute(\"x\")); });",
];

#[test]
fn control_a_property_named_path_or_detail_beside_a_computed_write_keeps_the_folds() {
    for read in ORDINARY_READS {
        for write in [
            "const el = document.createElement(\"div\"); el[name] = 1;",
            "((o, k) => { o[k] = 1; })(box, name);",
        ] {
            let source = format!("{read} {write}");
            assert!(folds(&[&format!("{source} {OUT}")]), "{source}");
            assert!(folds(&[&source, OUT]), "{source}");
        }
    }
}

#[test]
fn control_a_slice_of_what_is_no_event_path_does_not_hand_on_a_window() {
    let write = "((o, k) => { o[k] = 1; })(box, name);";
    for take in [
        "const text = opts.source; use(text.slice(1));",
        "const { source } = opts; use(source.slice(0, 2));",
        "use([1, 2].find(isOpen), items.at(-1));",
    ] {
        let source = format!("{take} {write} {OUT}");
        assert!(folds(&[&source]), "{source}");
    }
}
