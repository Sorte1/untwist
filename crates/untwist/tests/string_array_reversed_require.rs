use untwist::{Options, Pipeline};

const SOURCE: &str = "var _0 = [\"htap:edon\", \"split\", \"\", \"reverse\", \"join\", \"log\", \"basename\"];\nconst p = require(_0[0][_0[1]](_0[2])[_0[3]]()[_0[4]](_0[2]));\nconsole[_0[5]](p[_0[6]](\"/srv/report.txt\"));\n";

fn run(unsafe_transforms: bool, source: &str) -> String {
    let options = Options {
        unsafe_transforms,
        ..Options::default()
    };
    Pipeline::new(options).run(source).code().to_string()
}

#[test]
fn an_array_that_names_a_node_builtin_as_reversed_text_is_inlined_under_unsafe() {
    let out = run(true, SOURCE);
    assert!(!out.contains("_0"), "{out}");
    assert!(out.contains("console.log"), "{out}");
}

#[test]
fn the_default_lane_does_not_assume_the_string_methods_that_reverse_the_text() {
    let out = run(false, SOURCE);
    assert!(out.contains("_0["), "{out}");
}

#[test]
fn a_reversed_text_that_is_not_a_listed_builtin_keeps_the_array_declared() {
    let source = SOURCE.replace("htap:edon", "sf:edon");
    let out = run(true, &source);
    assert!(out.contains("var _0 = "), "{out}");
}
