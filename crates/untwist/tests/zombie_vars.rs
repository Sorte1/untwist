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
