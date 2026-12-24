mod common;

use common::{conservative_run, default_run};
use oxc_allocator::Allocator;
use untwist_deobfuscate::control_flow_object::boxed;

const CONTROLLER: &str = r#"function outer() {
  var c = {};
  c.ZLrZj = function (A, k) {
    return A === k;
  };
  c.pJoDw = "RJHJy";
  var T = c;
  return function (k) {
    if (T.ZLrZj(T.pJoDw, T.pJoDw)) {
      k();
    } else {
      c = true;
    }
  };
}"#;

fn run(source: &str) -> String {
    let alloc = Allocator::default();
    default_run(&alloc, source, boxed)
}

fn edited(from: &str, to: &str) -> String {
    assert_eq!(CONTROLLER.matches(from).count(), 1, "{from}");
    CONTROLLER.replace(from, to)
}

fn drops_the_write(source: &str) {
    let output = run(source);
    assert!(!output.contains("c = true"), "{output}");
    assert!(output.contains("k()"), "{output}");
}

fn keeps_the_write(source: &str) {
    let output = run(source);
    assert!(output.contains("c = true"), "{output}");
    assert!(output.contains("T = c"), "{output}");
}

#[test]
fn a_write_to_the_object_name_in_a_branch_its_alias_proves_dead_is_removed() {
    drops_the_write(CONTROLLER);
}

#[test]
fn a_dead_write_outside_a_statement_list_waits_for_its_braces() {
    let source = edited("{\n      c = true;\n    }", "c = true;");
    keeps_the_write(&source);
    let (output, _) = common::run_all_stages_extended(&source);
    assert!(!output.contains("c = true"), "{output}");
    assert!(!output.contains("ZLrZj"), "{output}");
}

#[test]
fn a_dead_write_inside_an_expression_that_runs_is_kept() {
    keeps_the_write(&edited(
        "    if (T.ZLrZj(T.pJoDw, T.pJoDw)) {\n      k();\n    } else {\n      c = true;\n    }",
        "    k(T.ZLrZj(T.pJoDw, T.pJoDw) ? 1 : (c = true));",
    ));
}

#[test]
fn a_function_that_escaped_from_a_dead_branch_does_not_exist_so_its_write_goes() {
    drops_the_write(&edited(
        "c = true;",
        "sink = function () {\n        c = true;\n      };",
    ));
}

#[test]
fn every_stage_then_folds_the_object_away() {
    let (output, _) = common::run_all_stages_extended(CONTROLLER);
    assert!(!output.contains("ZLrZj"), "{output}");
    assert!(!output.contains("RJHJy"), "{output}");
}

#[test]
fn the_conservative_lane_keeps_the_write() {
    let alloc = Allocator::default();
    assert!(conservative_run(&alloc, CONTROLLER, boxed).contains("c = true"));
}

#[test]
fn a_write_in_the_branch_that_runs_is_kept() {
    keeps_the_write(&edited("return A === k", "return A !== k"));
}

#[test]
fn a_write_under_a_test_the_object_does_not_decide_is_kept() {
    keeps_the_write(&edited("T.ZLrZj(T.pJoDw, T.pJoDw)", "T.ZLrZj(T.pJoDw, k)"));
}

#[test]
fn a_second_write_that_runs_keeps_both() {
    keeps_the_write(&edited("k();", "k(); c = false;"));
}

#[test]
fn a_live_read_of_the_object_name_keeps_the_write() {
    keeps_the_write(&edited("k();", "k(c);"));
}

#[test]
fn a_live_change_through_the_object_name_keeps_the_write() {
    keeps_the_write(&edited("k();", "k(); c.pJoDw = k;"));
}

#[test]
fn a_change_through_the_alias_keeps_the_write() {
    keeps_the_write(&edited("k();", "k(); T.pJoDw = k;"));
}

#[test]
fn an_alias_that_escapes_keeps_the_write() {
    keeps_the_write(&edited("k();", "k(T);"));
}

#[test]
fn an_alias_read_under_a_key_the_object_lacks_keeps_the_write() {
    keeps_the_write(&edited("k();", "k(); T.__defineGetter__(\"pJoDw\", k);"));
}

#[test]
fn a_rebound_alias_keeps_the_write() {
    keeps_the_write(&edited("k();", "k(); T = k;"));
}

#[test]
fn a_statement_between_the_keys_and_the_alias_keeps_the_write() {
    keeps_the_write(&edited("  var T = c;", "  hook();\n  var T = c;"));
}

#[test]
fn a_key_whose_value_runs_code_keeps_the_write() {
    keeps_the_write(&edited("c.pJoDw = \"RJHJy\"", "c.pJoDw = pick()"));
}

#[test]
fn a_prototype_key_keeps_the_write() {
    keeps_the_write(&edited(
        "  var T = c;",
        "  c.__proto__ = \"abcde\";\n  var T = c;",
    ));
}

#[test]
fn a_direct_eval_keeps_the_write() {
    keeps_the_write(&edited("k();", "k(); eval(k);"));
}

#[test]
fn a_block_function_that_may_rebind_the_alias_keeps_the_write() {
    keeps_the_write(&edited(
        "  return function (k) {",
        "  {\n    function T() {}\n  }\n  return function (k) {",
    ));
}

#[test]
fn a_redeclared_object_name_keeps_the_write() {
    keeps_the_write(&edited(
        "  return function (k) {",
        "  var c = hook();\n  return function (k) {",
    ));
}

#[test]
fn a_script_global_keeps_the_write() {
    let body = CONTROLLER
        .trim_start_matches("function outer() {\n")
        .trim_end_matches('}')
        .replace("return function", "sink = function");
    keeps_the_write(&body);
}
