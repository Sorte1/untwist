#[path = "common/window_page.rs"]
mod window_page;

use window_page::{assert_none_throws, assert_same, folds, split, written, HELPED, OUT};

const ROUTES: [&str; 13] = [
    "e.composedPath().pop()",
    "e.composedPath().at(-1)",
    "e.composedPath().reverse().shift()",
    "e.composedPath().find((x) => x === globalThis)",
    "e.composedPath().findLast((x) => x === globalThis)",
    "e.composedPath().slice(-1)[0]",
    "e.composedPath().filter((x) => x === globalThis)[0]",
    "e[\"composed\" + \"Path\"]().pop()",
    "(e.composedPath ? e.composedPath() : []).pop()",
    "(e.none || e.composedPath()).pop()",
    "e.relatedTarget",
    "((p) => p)(e.composedPath()).pop()",
    "(0, e.relatedTarget)",
];

const LISTS: [&str; 2] = [
    "const p = e.composedPath(); w = p.pop();",
    "let p; p = e.composedPath(); w = p.at(-1);",
];

const PICKS: [&str; 2] = [
    "({ relatedTarget: w } = e);",
    "const { relatedTarget } = e; w = relatedTarget;",
];

const DIRECT: [&str; 4] = [
    "for (const k of [\"JSON\"]) SRC[k] = FAKE;",
    "for (const k of [\"JSON\"]) Object.assign(SRC, { [k]: FAKE });",
    "for (const k of [\"JSON\"]) Object.defineProperty(SRC, k, { value: FAKE, configurable: true });",
    "for (const k of [\"JSON\"]) Reflect.set(SRC, k, FAKE);",
];

fn takes() -> Vec<String> {
    ROUTES
        .iter()
        .map(|route| format!("w = {route};"))
        .chain(LISTS.iter().chain(&PICKS).map(|take| take.to_string()))
        .collect()
}

fn route_rows() -> Vec<Vec<String>> {
    takes()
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
fn a_window_taken_from_an_event_is_seen_by_a_computed_write() {
    assert_none_throws(&route_rows());
    assert_same(&route_rows());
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
fn a_computed_write_to_an_element_or_a_call_result_keeps_the_folds() {
    for element in ELEMENTS {
        for write in PAGE_WRITES {
            let source = write.replace("SRC", element);
            assert!(folds(&[&format!("{source} {OUT}")]), "{source}");
            assert!(folds(&[&source, OUT]), "{source}");
        }
    }
}

const ORDINARY_READS: [&str; 8] = [
    "use(opts.path);",
    "use(opts.path.slice(1));",
    "const { path } = opts; use(path);",
    "cfg = { v: opts.path };",
    "const t = opts.path; use(t[0]);",
    "on((e) => { use(e.detail); });",
    "on((e) => { const { detail } = e; use(detail); });",
    "function g(e) { return e.detail; }",
];

#[test]
fn a_property_named_path_or_detail_beside_a_computed_write_keeps_the_folds() {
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
fn a_slice_of_what_is_no_event_path_does_not_hand_on_a_window() {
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
