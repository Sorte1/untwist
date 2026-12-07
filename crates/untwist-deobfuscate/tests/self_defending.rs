mod common;

use oxc_allocator::Allocator;
use untwist_core::parse::parse_program;
use untwist_core::print::{print, PrintStyle};

const CONTROLLER: &str = "var e = (function () {\n  var f = !![];\n  return function (g, h) {\n    var i = f ? function () {\n      if (h) {\n        var j = h['apply'](g, arguments);\n        h = null;\n        return j;\n      }\n    } : function () {};\n    f = ![];\n    return i;\n  };\n})();\n";

fn source_check(own: &str) -> String {
    format!(
        "function () {{ return {own}.toString().search('(((.+)+)+)+$').toString().constructor({own}).search('(((.+)+)+)+$'); }}"
    )
}

fn console_disable(controller: &str) -> String {
    format!(
        "function () {{ var that; try {{ var global = Function('return (function() {{}}.constructor(\"return this\")( ));'); that = global(); }} catch (e) {{ that = window; }} var object = that.console = that.console || {{}}; var methods = ['log', 'warn', 'info', 'error', 'exception', 'table', 'trace']; for (var at = 0; at < methods.length; at++) {{ var bound = {controller}.constructor.prototype.bind({controller}); var name = methods[at]; var original = object[name] || bound; bound.__proto__ = {controller}.bind({controller}); bound.toString = original.toString.bind(original); object[name] = bound; }} }}"
    )
}

fn run<'a>(alloc: &'a Allocator, source: &'a str) -> String {
    common::run_ctors(alloc, source, &untwist_deobfuscate::protections_ctors()).0
}

fn run_with_notes<'a>(alloc: &'a Allocator, source: &'a str) -> (String, Vec<String>) {
    common::run_ctors(alloc, source, &untwist_deobfuscate::protections_ctors())
}

fn printed(source: &str) -> String {
    let alloc = Allocator::default();
    let parsed = parse_program(&alloc, source);
    print(&parsed.program, PrintStyle::Pretty)
}

#[test]
fn the_controller_and_its_immediate_call_are_removed() {
    let alloc = Allocator::default();
    let callback = console_disable("e");
    let source = format!(
        "function hi() {{\n{CONTROLLER}  (function () {{\n    e(this, {callback})();\n  }})();\n  console.log('x');\n}}"
    );
    let out = run(&alloc, &source);
    assert_eq!(out.trim(), "function hi() {\n  console.log(\"x\");\n}");
}

#[test]
fn the_variable_form_is_removed_with_its_calls() {
    let alloc = Allocator::default();
    let callback = source_check("sd");
    let source = format!(
        "function hi() {{\n{CONTROLLER}  var sd = e(this, {callback});\n  sd();\n  console.log('x');\n}}"
    );
    let out = run(&alloc, &source);
    assert_eq!(out.trim(), "function hi() {\n  console.log(\"x\");\n}");
}

#[test]
fn an_unrelated_iife_is_kept() {
    let alloc = Allocator::default();
    let source = "(function () {\n  console.log(1);\n})();";
    let out = run(&alloc, source);
    assert!(out.contains("console.log(1)"), "{out}");
    assert_eq!(out, printed(source));
}

#[test]
fn an_empty_iife_in_a_file_with_no_controller_is_kept() {
    let alloc = Allocator::default();
    let source = "(function () {})();\nconsole.log(1);";
    let out = run(&alloc, source);
    assert_eq!(out, printed(source));
}

#[test]
fn an_outer_shell_whose_inner_function_is_not_the_template_is_kept() {
    let alloc = Allocator::default();
    let source = "var e = (function () {\n  var f = !![];\n  return function (g, h) {\n    return h;\n  };\n})();\ne(this, function () {})();\nconsole.log(1);";
    let out = run(&alloc, source);
    assert!(out.contains("var e ="), "{out}");
    assert_eq!(out, printed(source));
}

#[test]
fn an_empty_iife_beside_a_controller_is_swept_with_it() {
    let alloc = Allocator::default();
    let source = format!("{CONTROLLER}(function () {{}})();\nconsole.log(1);");
    let out = run(&alloc, &source);
    assert_eq!(out.trim(), "console.log(1);");
}

#[test]
fn a_shell_that_carries_other_work_keeps_the_shell() {
    let alloc = Allocator::default();
    let callback = console_disable("e");
    let source = format!(
        "{CONTROLLER}(function () {{\n  e(this, {callback})();\n  console.log(2);\n}})();\nconsole.log(1);"
    );
    let out = run(&alloc, &source);
    assert!(out.contains("console.log(2)"), "{out}");
    assert!(!out.contains("var e ="), "{out}");
}

#[test]
fn under_conservative_a_string_literal_left_at_the_head_of_the_program_becomes_a_directive_again() {
    let alloc = Allocator::default();
    let source = format!("{CONTROLLER}\"use strict\";\nconsole.log(1);");
    let out = run(&alloc, &source);
    assert_eq!(out.trim(), "\"use strict\";\nconsole.log(1);");
    assert!(!out.contains("(\"use strict\")"), "{out}");
    assert_eq!(common::directive_count(&out), 1);
}

#[test]
fn under_conservative_a_string_literal_left_at_the_head_of_a_function_body_becomes_a_directive_again(
) {
    let alloc = Allocator::default();
    let source =
        format!("function hi() {{\n{CONTROLLER}  \"use strict\";\n  console.log('x');\n}}");
    let out = run(&alloc, &source);
    assert_eq!(
        out.trim(),
        "function hi() {\n  \"use strict\";\n  console.log(\"x\");\n}"
    );
    assert!(!out.contains("(\"use strict\")"), "{out}");
}

#[test]
fn a_surviving_head_that_is_not_a_string_literal_is_left_alone() {
    let alloc = Allocator::default();
    let source = format!("{CONTROLLER}console.log(1);");
    let out = run(&alloc, &source);
    assert_eq!(out.trim(), "console.log(1);");
    assert_eq!(common::directive_count(&out), 0);
}

#[test]
fn a_string_literal_that_is_not_at_the_head_stays_an_expression() {
    let alloc = Allocator::default();
    let source = format!("console.log(0);\n{CONTROLLER}\"use strict\";\nconsole.log(1);");
    let out = run(&alloc, &source);
    assert!(out.contains("console.log(0)"), "{out}");
    assert!(out.contains("use strict"), "{out}");
    assert_eq!(common::directive_count(&out), 0);
}

const SHADOWING_LOCAL: &str = "function work() {\n  var e = function (a, b) {\n    return b;\n  };\n  var out = e(0, function () {\n    return 42;\n  });\n  return out();\n}\nconsole.log(work());";

const A_NESTED_SCOPE_THAT_REUSES_THE_NAME: &str = "function outer() {\n  var e = function (a, b) {\n    return b;\n  };\n  var sd = e(this, function () {\n    return 7;\n  });\n  return sd();\n}\nconsole.log(outer());";

#[test]
fn a_shadowing_local_with_the_controller_name_keeps_its_own_code() {
    let alloc = Allocator::default();
    let source = format!("{CONTROLLER}{SHADOWING_LOCAL}");
    let out = run(&alloc, &source);
    assert_eq!(out, printed(SHADOWING_LOCAL));
}

#[test]
fn a_nested_scope_that_reuses_the_controller_name_keeps_its_own_calls() {
    let alloc = Allocator::default();
    let source = format!("{CONTROLLER}{A_NESTED_SCOPE_THAT_REUSES_THE_NAME}");
    let out = run(&alloc, &source);
    assert_eq!(out, printed(A_NESTED_SCOPE_THAT_REUSES_THE_NAME));
}

#[test]
fn a_controller_declared_beside_a_sibling_declarator_is_kept() {
    let alloc = Allocator::default();
    let source = format!(
        "{}console.log(keep);",
        CONTROLLER.replacen("})();\n", "})(), keep = 42;\n", 1)
    );
    let (out, notes) = run_with_notes(&alloc, &source);
    assert_eq!(out, printed(&source));
    assert!(notes.is_empty(), "{notes:?}");
}

#[test]
fn a_controller_reference_the_template_cannot_account_for_refuses_the_removal() {
    let alloc = Allocator::default();
    let source = format!("{CONTROLLER}console.log(typeof e);");
    let (out, notes) = run_with_notes(&alloc, &source);
    assert_eq!(out, printed(&source));
    assert!(
        notes
            .iter()
            .any(|note| note == untwist_deobfuscate::notes::SELF_DEFENDING_REFERENCE_KEPT),
        "{notes:?}"
    );
}

#[test]
fn a_block_a_control_flow_fold_respanned_is_still_removed() {
    let alloc = Allocator::default();
    let callback = source_check("sd");
    let source = format!(
        "function hi() {{\n{CONTROLLER}  var cff = {{ HLAuI: function (a, b, c) {{ return a(b, c); }} }};\n  var sd = cff.HLAuI(e, this, {callback});\n  sd();\n  console.log('x');\n}}"
    );
    let groups = vec![
        vec![untwist_deobfuscate::control_flow_object::boxed as untwist_core::pass::PassCtor],
        untwist_deobfuscate::protections_ctors(),
    ];
    let out = common::run_ctor_groups(&alloc, &source, &groups);
    assert_eq!(
        out.trim(),
        "function hi() {\n  console.log(\"x\");\n}",
        "the fold gives every node it splices a fresh span, so the reference to sd inside the \
         removed statement no longer sits inside that statement's span"
    );
}

fn run_extended<'a>(alloc: &'a Allocator, source: &'a str) -> String {
    common::run_ctors_extended(alloc, source, &untwist_deobfuscate::protections_ctors())
}

#[test]
fn the_default_lane_keeps_a_string_literal_left_at_the_head_of_the_program_inert() {
    let alloc = Allocator::default();
    let source = format!("{CONTROLLER}\"use strict\";\nconsole.log(1);");
    let out =
        common::run_ctors_default_lane(&alloc, &source, &untwist_deobfuscate::protections_ctors());
    assert_eq!(out.trim(), "(\"use strict\");\nconsole.log(1);");
    assert_eq!(common::directive_count(&out), 0);
}

#[test]
fn the_default_lane_keeps_a_string_literal_left_at_the_head_of_a_function_body_inert() {
    let alloc = Allocator::default();
    let source =
        format!("function hi() {{\n{CONTROLLER}  \"use strict\";\n  console.log('x');\n}}");
    let out =
        common::run_ctors_default_lane(&alloc, &source, &untwist_deobfuscate::protections_ctors());
    assert_eq!(
        out.trim(),
        "function hi() {\n  (\"use strict\");\n  console.log(\"x\");\n}"
    );
}

#[test]
fn extended_a_directive_the_input_already_had_is_kept() {
    let alloc = Allocator::default();
    let source = format!("\"use strict\";\n{CONTROLLER}console.log(1);");
    let out = run_extended(&alloc, &source);
    assert_eq!(out.trim(), "\"use strict\";\nconsole.log(1);");
    assert_eq!(common::directive_count(&out), 1);
}

#[test]
fn bare_var_declarations_left_inside_the_controller_do_not_hide_it() {
    let alloc = Allocator::default();
    let controller = CONTROLLER
        .replace(
            "if (h) {\n",
            "if (h) {\n        var k;\n        var l, m;\n",
        )
        .replace("    f = ![];\n", "    var n;\n    f = ![];\n");
    let callback = source_check("sd");
    let source = format!(
        "function hi() {{\n{controller}  var sd = e(this, {callback});\n  sd();\n  console.log('x');\n}}"
    );
    let out = run(&alloc, &source);
    assert_eq!(out.trim(), "function hi() {\n  console.log(\"x\");\n}");
}

#[test]
fn a_bare_var_that_shadows_the_controllers_flag_keeps_it() {
    let alloc = Allocator::default();
    let controller = CONTROLLER.replace("    f = ![];\n", "    var f;\n    f = ![];\n");
    let source = format!(
        "function hi() {{\n{controller}  var sd = e(this, function () {{ return 1; }});\n  sd();\n  console.log('x');\n}}"
    );
    let out = run(&alloc, &source);
    assert!(out.contains("sd()"), "{out}");
}

#[test]
fn a_bare_var_that_shadows_the_guarded_function_keeps_it() {
    let alloc = Allocator::default();
    let controller = CONTROLLER.replace("if (h) {\n", "if (h) {\n        var h;\n");
    let source = format!(
        "function hi() {{\n{controller}  var sd = e(this, function () {{ return 1; }});\n  sd();\n  console.log('x');\n}}"
    );
    let out = run(&alloc, &source);
    assert!(out.contains("sd()"), "{out}");
}

const ARROW_CONTROLLER: &str = "(() => {\n  let n = true;\n  return function (t, o) {\n    const e = n ? function () {\n      let e;\n      if (o) {\n        e = o.apply(t, arguments);\n        o = null;\n        return e;\n      }\n    } : function () {};\n    n = false;\n    return e;\n  };\n})()";

const FLAGGED_RETURNER: &str = "var r = (n, t) => {\n    const e = o ? function () {\n      let e;\n      if (t) {\n        e = t.apply(n, arguments);\n        t = null;\n        return e;\n      }\n    } : function () {};\n    o = false;\n    return e;\n  };\n";

#[test]
fn an_arrow_controller_called_where_it_is_built_is_removed_with_its_call() {
    let alloc = Allocator::default();
    let callback = source_check("t");
    let source = format!(
        "function hi() {{\n  const t = {ARROW_CONTROLLER}(this, {callback});\n  t();\n  console.log('x');\n}}"
    );
    let out = run(&alloc, &source);
    assert_eq!(out.trim(), "function hi() {\n  console.log(\"x\");\n}");
}

#[test]
fn a_returner_whose_flag_is_set_beside_it_is_removed_with_its_calls() {
    let alloc = Allocator::default();
    let callback = source_check("s");
    let source = format!(
        "function hi() {{\n  o = true;\n  var o;\n  {FLAGGED_RETURNER}  var s = r(this, {callback});\n  s();\n  console.log('x');\n}}"
    );
    let out = run(&alloc, &source);
    assert!(!out.contains("apply"), "{out}");
    assert!(!out.contains("s()"), "{out}");
    assert!(out.contains("console.log(\"x\")"), "{out}");
}

#[test]
fn a_returner_whose_flag_is_never_set_is_kept() {
    let alloc = Allocator::default();
    let source = format!(
        "function hi() {{\n  var o;\n  {FLAGGED_RETURNER}  var s = r(this, () => 1);\n  s();\n  console.log('x');\n}}"
    );
    let out = run(&alloc, &source);
    assert!(out.contains("apply"), "{out}");
}

#[test]
fn a_guarded_function_whose_result_is_not_declared_is_kept() {
    let alloc = Allocator::default();
    let source = "function hi() {\n  const t = (() => {\n    let n = true;\n    return function (t, o) {\n      const e = n ? function () {\n        if (o) {\n          e = o.apply(t, arguments);\n          o = null;\n          return e;\n        }\n      } : function () {};\n      n = false;\n      return e;\n    };\n  })()(this, () => 1);\n  t();\n  console.log('x');\n}";
    let out = run(&alloc, source);
    assert!(out.contains("apply"), "{out}");
}

#[test]
fn under_unsafe_a_prologue_the_protection_displaced_becomes_a_directive_again() {
    let alloc = Allocator::default();
    let source =
        format!("function hi() {{\n{CONTROLLER}  \"use strict\";\n  console.log('x');\n}}");
    let out =
        common::run_ctors_extended(&alloc, &source, &untwist_deobfuscate::protections_ctors());
    assert_eq!(
        out.trim(),
        "function hi() {\n  \"use strict\";\n  console.log(\"x\");\n}"
    );
}

const BOOTSTRAP: &str = "(() => {\n  var t = { 1: (m, e) => { e.ready = 1; } };\n  var c = {};\n  function r(i) {\n    var x = c[i];\n    if (x !== undefined) return x.exports;\n    var m = c[i] = { exports: {} };\n    t[i](m, m.exports, r);\n    return m.exports;\n  }\n  r(1);\n})();\n";

fn beside_a_bootstrap(bootstrap: &str) -> String {
    let callback = source_check("sd");
    format!("{CONTROLLER}var sd = e(this, {callback});\nsd();\n{bootstrap}")
}

#[test]
fn a_block_beside_a_proven_webpack_bootstrap_is_removed() {
    let alloc = Allocator::default();
    let source = beside_a_bootstrap(BOOTSTRAP);
    let out =
        common::run_ctors_default_lane(&alloc, &source, &untwist_deobfuscate::protections_ctors());
    assert!(!out.contains("var sd"), "{out}");
    assert!(out.contains("t[i](m, m.exports, r)"), "{out}");
}

#[test]
fn a_block_beside_an_unproven_webpack_bootstrap_is_kept() {
    let variants = [
        (
            "table written",
            BOOTSTRAP.replace("  r(1);", "  t[1] = function () {};\n  r(1);"),
        ),
        (
            "require escapes",
            BOOTSTRAP.replace("  r(1);", "  globalThis.r = r;\n  r(1);"),
        ),
        (
            "unknown module id",
            BOOTSTRAP.replace("  r(1);", "  r(globalThis.id);"),
        ),
        (
            "named module key",
            BOOTSTRAP
                .replace("var t = { 1:", "var t = { constructor:")
                .replace("r(1)", "r(\"constructor\")"),
        ),
    ];
    for (label, bootstrap) in variants {
        assert_ne!(bootstrap, BOOTSTRAP, "{label}");
        let alloc = Allocator::default();
        let source = beside_a_bootstrap(&bootstrap);
        let out = common::run_ctors_default_lane(
            &alloc,
            &source,
            &untwist_deobfuscate::protections_ctors(),
        );
        assert!(out.contains("var sd"), "{label} drops the block:\n{out}");
    }
}
