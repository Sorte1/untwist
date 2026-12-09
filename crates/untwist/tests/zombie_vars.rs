use untwist::{Options, Pipeline};

fn run(source: &str, unsafe_transforms: bool, commonjs_goal: bool) -> String {
    let options = Options {
        unsafe_transforms,
        commonjs_goal,
        ..Options::default()
    };
    Pipeline::new(options).run(source).code().to_string()
}

fn safe(source: &str) -> String {
    run(source, false, false)
}

fn unsafe_lane(source: &str) -> String {
    run(source, true, false)
}

const LOCAL: &str = "function f(n) {\n  var _ = 7;\n  var count = n;\n  _ = 4 + 0;\n  return count;\n}\nconsole.log(f(3));";

const TOP_LEVEL: &str = "var _2 = 8;\nconst a = 1;\n_2 = \"_2\";\nconsole.log(a);";

#[test]
fn a_write_only_local_with_literal_writes_goes_in_both_lanes() {
    for out in [safe(LOCAL), unsafe_lane(LOCAL)] {
        assert!(!out.contains('_'), "{out}");
        assert!(out.contains("console.log(f(3))"), "{out}");
    }
}

#[test]
fn a_write_only_top_level_var_of_a_classic_script_goes_only_under_unsafe() {
    assert!(safe(TOP_LEVEL).contains("_2"), "{}", safe(TOP_LEVEL));
    let out = unsafe_lane(TOP_LEVEL);
    assert!(!out.contains("_2"), "{out}");
}

#[test]
fn a_write_only_top_level_var_of_a_commonjs_module_goes_in_the_default_lane() {
    let out = run(TOP_LEVEL, false, true);
    assert!(!out.contains("_2"), "{out}");
}

#[test]
fn a_top_level_var_the_program_may_reach_through_the_global_object_is_kept() {
    let sources = [
        "var _2 = 8;\n_2 = 9;\nconsole.log(Object.keys(globalThis).length);",
        "var _2 = 8;\n_2 = 9;\nconsole.log(globalThis[k]);",
        "var _2 = 8;\n_2 = 9;\nconsole.log(this._2);",
    ];
    for source in sources {
        let out = unsafe_lane(source);
        assert!(out.contains("_2 = 9"), "{source}\n{out}");
    }
}

#[test]
fn a_var_that_is_read_or_written_with_effects_is_kept() {
    let sources = [
        "function f() {\n  var _ = 7;\n  _ = 4;\n  return typeof _;\n}\nconsole.log(f());",
        "function f(g) {\n  var _ = 7;\n  _ = g();\n  return 1;\n}\nconsole.log(f(Math.random));",
        "function f(c) {\n  var _ = 7;\n  _ += 4;\n  return 1;\n}\nconsole.log(f(1));",
    ];
    for source in sources {
        let out = safe(source);
        assert!(
            out.contains("_ = 7") || out.contains("_ = 11"),
            "{source}\n{out}"
        );
    }
}

#[test]
fn a_var_that_shares_a_name_with_a_catch_parameter_is_kept() {
    let source = "function f() {\n  try {\n    throw 1;\n  } catch (_) {\n    var _ = 2;\n    _ = 3;\n    console.log(\"c\");\n  }\n  return 0;\n}\nconsole.log(f());";
    let out = safe(source);
    assert!(out.contains("_ = 3"), "{out}");
}

#[test]
fn a_var_with_two_declarations_or_a_parameter_name_is_kept() {
    let sources = [
        "function f() {\n  var _ = 1;\n  var _ = 2;\n  _ = 3;\n  return 0;\n}\nconsole.log(f());",
        "function f(_) {\n  var _ = 1;\n  _ = 3;\n  return arguments[0];\n}\nconsole.log(f(5));",
    ];
    for source in sources {
        let out = safe(source);
        assert!(out.contains("_ = 3"), "{source}\n{out}");
    }
}

#[test]
fn a_var_a_direct_eval_may_read_is_kept_in_both_lanes() {
    let source = "function f() {\n  a = 1;\n  eval(\"var b = a + 1\");\n  return b;\n  var a;\n}\nconsole.log(f());";
    for out in [safe(source), unsafe_lane(source)] {
        assert!(out.contains("a = 1"), "{out}");
    }
}

fn node_mismatches(programs: &[(&str, &str)]) -> Vec<String> {
    let Some(node) = untwist_testing::node_rows::node_or_skip() else {
        return Vec::new();
    };
    let rows: Vec<(String, String)> = programs
        .iter()
        .map(|(label, program)| (label.to_string(), program.to_string()))
        .collect();
    let modes: [untwist_testing::node_rows::Mode<'_>; 2] =
        [("default", &safe), ("unsafe", &unsafe_lane)];
    untwist_testing::node_rows::mismatches(&node, &rows, &modes)
}

const THROWING_WRITES: [(&str, &str); 6] = [
    ("bigint-mix", "function f() { var z = 1n + 1; z = 2; }\ntry { f(); console.log(\"no throw\"); } catch (e) { console.log(\"threw\"); }"),
    ("bigint-plus", "function f() { var z; z = +1n; }\ntry { f(); console.log(\"no throw\"); } catch (e) { console.log(\"threw\"); }"),
    ("in-primitive", "function g() { var z = 1; z = 1 in 2; }\ntry { g(); console.log(\"no throw\"); } catch (e) { console.log(\"threw\"); }"),
    ("instanceof-primitive", "function h() { var z = 1; z = 1 instanceof 2; }\ntry { h(); console.log(\"no throw\"); } catch (e) { console.log(\"threw\"); }"),
    ("bigint-range", "function i() { var z; z = 2n ** -1n; }\ntry { i(); console.log(\"no throw\"); } catch (e) { console.log(\"threw\"); }"),
    ("bigint-divide", "function i() { var z = 1n / 0n; z = 1; }\ntry { i(); console.log(\"no throw\"); } catch (e) { console.log(\"threw\"); }"),
];

#[test]
fn a_write_that_can_throw_keeps_its_var_in_both_lanes() {
    for (label, source) in THROWING_WRITES {
        for out in [safe(source), unsafe_lane(source)] {
            assert!(out.contains("z = "), "{label}\n{out}");
        }
    }
    let wrong = node_mismatches(&THROWING_WRITES);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_throwing_top_level_write_of_a_commonjs_module_is_kept() {
    let source = "var zq = 1;\nzq = 1 in 2;\nconsole.log(\"after\");";
    let out = run(source, false, true);
    assert!(out.contains("1 in 2"), "{out}");
}

#[test]
fn a_throwing_top_level_write_of_a_classic_script_is_kept_under_unsafe() {
    let source = "var zq = 1n + 1;\nzq = 2;\nconsole.log(\"after\");";
    let out = unsafe_lane(source);
    assert!(out.contains("1n + 1"), "{out}");
}

const REGEXP_OPERANDS: [(&str, &str); 3] = [
    ("regexp-concat", "RegExp.prototype.toString = function () { console.log(\"side\"); return \"\"; };\nfunction f() { var z = /a/ + \"\"; z = 2; return 1; }\nconsole.log(f());"),
    ("regexp-negate", "RegExp.prototype.valueOf = function () { console.log(\"side\"); return 1; };\nfunction f() { var z = 1; z = -/a/; return 1; }\nconsole.log(f());"),
    ("regexp-compare", "RegExp.prototype.toString = function () { console.log(\"side\"); return \"\"; };\nfunction f() { var z = 1; z = /a/ == \"x\"; return 1; }\nconsole.log(f());"),
];

#[test]
fn an_operator_over_a_regexp_literal_keeps_its_var() {
    for (label, source) in REGEXP_OPERANDS {
        let out = safe(source);
        assert!(out.contains("/a/"), "{label}\n{out}");
    }
    let defaults: Vec<(String, String)> = REGEXP_OPERANDS
        .iter()
        .map(|(label, program)| (label.to_string(), program.to_string()))
        .collect();
    let Some(node) = untwist_testing::node_rows::node_or_skip() else {
        return;
    };
    let modes: [untwist_testing::node_rows::Mode<'_>; 1] = [("default", &safe)];
    let wrong = untwist_testing::node_rows::mismatches(&node, &defaults, &modes);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn inert_writes_over_regexps_bigints_and_global_constants_still_go() {
    let source = "function l() {\n  var z = /a/g;\n  z = !0;\n  z = -1;\n  z = \"s\" + 1;\n  z = null ?? 2;\n  z = 1 ? void 0 : 2;\n  z = typeof 1n;\n  z = !/a/;\n  z = NaN;\n  z = -Infinity;\n  z = 1n;\n  return 7;\n}\nconsole.log(l());";
    for out in [safe(source), unsafe_lane(source)] {
        assert!(!out.contains("z"), "{out}");
    }
}

#[test]
fn a_shadowed_undefined_write_keeps_its_var() {
    let source = "function f(undefined) {\n  var z = 1;\n  z = undefined;\n  return 1;\n}\nconsole.log(f());";
    let out = safe(source);
    assert!(out.contains("z = undefined"), "{out}");
}
