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

const MAP_METHODS: &str = "var _0 = [\"set\", \"has\", \"get\", \"log\"];\nfunction memo(fn) {\n  const d = new Map();\n  return k => {\n    if (!d[_0[1]](k)) {\n      d[_0[0]](k, fn(k));\n    }\n    return d[_0[2]](k);\n  };\n}\nconsole[_0[3]](memo(x => x * 2)(3));\n";

#[test]
fn a_map_method_named_by_an_array_read_keeps_the_map_sealed() {
    for unsafe_transforms in [false, true] {
        let out = run(unsafe_transforms, MAP_METHODS);
        assert!(!out.contains("_0"), "unsafe={unsafe_transforms}\n{out}");
    }
}

#[test]
fn a_map_member_named_by_an_array_read_of_another_name_unseals_the_map() {
    let source = MAP_METHODS.replace("\"get\", \"log\"", "\"constructor\", \"log\"");
    let out = run(true, &source);
    assert!(out.contains("_0"), "{out}");
}
