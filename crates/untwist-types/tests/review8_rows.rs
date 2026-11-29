use untwist_types::{annotate, annotate_lane, Lane, Mode};

fn probe(name: &str) -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/probes/types2")
        .join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|err| panic!("{}: {err}", path.display()))
}

fn ts(source: &str) -> String {
    annotate(source, Mode::Ts).code
}

fn premised(source: &str) -> String {
    annotate_lane(source, Mode::Ts, None, Lane::Premised).code
}

#[test]
fn built_in_results_are_typed_in_a_run_that_patches_and_loads_nothing() {
    let out = ts(&probe("p-rows.js"));
    for needle in ["function show(label: string, value: number | string | boolean)"] {
        assert!(out.contains(needle), "{needle}\n{out}");
    }
    let jsdoc = annotate(&probe("p-rows.js"), Mode::Jsdoc).code;
    assert!(
        jsdoc.contains("@param {number | string | boolean} value"),
        "{jsdoc}"
    );
}

#[test]
fn a_receiver_that_reaches_other_code_gives_no_built_in_result() {
    let out = ts(&probe("h-shapes.js"));
    for name in ["joined", "time", "text", "has", "found", "sliced"] {
        assert!(!out.contains(&format!("{name}: ")), "{name}\n{out}");
    }
    assert!(out.contains("console.log("), "{out}");
}

#[test]
fn an_array_length_stays_a_number_whatever_reaches_the_array() {
    let source = "(function () {\n  function keep(list) {\n    list.length = 0;\n  }\n  const items = [1, 2];\n  keep(items);\n  function show(n) {\n    console.log(n);\n  }\n  show(items.length);\n})();\n";
    assert!(
        ts(source).contains("function show(n: number)"),
        "{}",
        ts(source)
    );
}

#[test]
fn a_patched_prototype_turns_every_built_in_row_off() {
    let out = ts(&probe("h-patch.js"));
    assert!(!out.contains("joined: ") && !out.contains("at: "), "{out}");
    assert_eq!(out, probe("h-patch.js"));
}

#[test]
fn a_prototype_re_pointed_through_reflect_keeps_sloppy_calls_open() {
    let out = ts(&probe("h-reflect.js"));
    assert!(!out.contains("f(a: 1)"), "{out}");
    assert!(out.contains("function s(a: 1): 1"), "{out}");
    assert!(!premised(&probe("h-reflect.js")).contains("f(a: 1)"));
}

#[test]
fn mapped_arguments_widen_or_open_the_parameters_they_reach() {
    let out = ts(&probe("p-sloppy.js"));
    for needle in [
        "function add(a: 1, b: 2): number",
        "function count(a: 2): 2",
        "function first(a: 3): 3",
        "function bump(a: number): number",
        "function swap(a: 5, b: \"x\" | 6): \"x\" | 6",
        "function grow(a: string): string",
        "function kept(a: 1 = 1): 1",
        "function strict(a: 5): 5",
        "function late(a: 7): 7",
    ] {
        assert!(out.contains(needle), "{needle}\n{out}");
    }
    let open = ts(&probe("h-arguments.js"));
    for name in [
        "escapes", "calls", "again", "opaque", "aliased", "spread", "target", "named", "parens",
    ] {
        assert!(
            !open.contains(&format!("function {name}(a:")),
            "{name}\n{open}"
        );
    }
    assert!(!open.contains("b: 2"), "{open}");
}

#[test]
fn the_premised_lane_types_what_outside_code_could_reach() {
    let source = probe("p-outside.js");
    let proven = ts(&source);
    assert!(!proven.contains("floor: number"), "{proven}");
    assert!(!proven.contains("a: 1"), "{proven}");
    let out = premised(&source);
    assert!(out.contains("const floor: number"), "{out}");
    assert!(out.contains("function add(a: 1, b: 2): number"), "{out}");
}

#[test]
fn the_premised_lane_still_reads_the_frames_the_run_itself_reads() {
    let source = "(function () {\n  function g() {\n    return g.caller;\n  }\n  function f(a) {\n    g();\n    return a;\n  }\n  console.log(f(1));\n})();\n";
    assert!(!premised(source).contains("a: 1"), "{}", premised(source));
}
