use untwist_core::pass::PassOptions;
use untwist_testing::{transform_with, Allocator};
use untwist_unminify::function_to_arrow;

fn run_with(source: &str, unsafe_transforms: bool, extended: bool) -> String {
    let alloc = Allocator::default();
    transform_with(
        &alloc,
        source,
        &[function_to_arrow::boxed],
        PassOptions {
            unsafe_transforms,
            extended,
            ..PassOptions::default()
        },
    )
}

fn in_function(body: &str) -> String {
    format!("function f() {{\n{body}\n}}")
}

fn assert_safe(body: &str, expected: &str) {
    assert_eq!(
        run_with(&in_function(body), false, true),
        in_function(expected)
    );
}

fn assert_stays(body: &str, unsafe_transforms: bool) {
    let source = in_function(body);
    assert_eq!(run_with(&source, unsafe_transforms, true), source);
}

#[test]
fn a_binding_only_ever_called_becomes_an_arrow() {
    assert_safe(
        "  var g = function (a) {\n    return a + 1;\n  };\n  return g(1) + g(2);",
        "  var g = (a) => {\n    return a + 1;\n  };\n  return g(1) + g(2);",
    );
}

#[test]
fn a_call_before_the_declaration_still_counts_as_a_call() {
    assert_safe(
        "  function h() {\n    return g();\n  }\n  var g = function () {\n    return 1;\n  };\n  return h();",
        "  function h() {\n    return g();\n  }\n  var g = () => {\n    return 1;\n  };\n  return h();",
    );
}

#[test]
fn an_unused_own_name_is_dropped() {
    assert_safe(
        "  var g = function named() {\n    return 1;\n  };\n  return g();",
        "  var g = () => {\n    return 1;\n  };\n  return g();",
    );
}

#[test]
fn conservative_leaves_every_function_alone() {
    let source = in_function("  var g = function () {\n    return 1;\n  };\n  return g();");
    assert_eq!(run_with(&source, true, false), source);
}

#[test]
fn a_constructed_binding_stays() {
    assert_stays("  var g = function () {};\n  return new g();", true);
}

#[test]
fn a_binding_read_as_a_value_stays() {
    assert_stays("  var g = function () {};\n  return g.prototype;", true);
}

#[test]
fn a_binding_passed_along_stays() {
    assert_stays("  var g = function () {};\n  use(g);", true);
}

#[test]
fn a_reassigned_binding_stays() {
    assert_stays(
        "  var g = function () {};\n  g = function () {};\n  return g();",
        true,
    );
}

#[test]
fn a_function_using_this_stays() {
    assert_stays(
        "  var g = function () {\n    return this;\n  };\n  return g();",
        true,
    );
}

#[test]
fn a_function_with_an_arrow_using_this_stays() {
    assert_stays(
        "  var g = function () {\n    return () => this;\n  };\n  return g()();",
        true,
    );
}

#[test]
fn a_function_using_arguments_stays() {
    assert_stays(
        "  var g = function () {\n    return arguments.length;\n  };\n  return g();",
        true,
    );
}

#[test]
fn a_function_using_new_target_stays() {
    assert_stays(
        "  var g = function () {\n    return new.target;\n  };\n  return g();",
        true,
    );
}

#[test]
fn a_generator_stays() {
    assert_stays("  var g = function* () {};\n  return g();", true);
}

#[test]
fn a_function_calling_its_own_name_stays() {
    assert_stays(
        "  var g = function h(n) {\n    return n && h(n - 1);\n  };\n  return g(2);",
        true,
    );
}

#[test]
fn duplicate_parameters_stay() {
    assert_stays(
        "  var g = function (a, a) {\n    return a;\n  };\n  return g(1, 2);",
        true,
    );
}

#[test]
fn a_function_with_a_nested_function_using_this_becomes_an_arrow() {
    assert_safe(
        "  var g = function () {\n    return function () {\n      return this;\n    };\n  };\n  return g();",
        "  var g = () => {\n    return function () {\n      return this;\n    };\n  };\n  return g();",
    );
}

#[test]
fn a_script_level_binding_stays() {
    let source = "var g = function () {};\ng();";
    assert_eq!(run_with(source, true, true), source);
}

#[test]
fn a_direct_eval_keeps_every_function() {
    assert_stays(
        "  var g = function () {};\n  eval(\"new g()\");\n  return g();",
        true,
    );
}

#[test]
fn a_callback_becomes_an_arrow_only_when_unsafe() {
    let body = "  return list.map(function (x) {\n    return x + 1;\n  });";
    assert_stays(body, false);
    assert_eq!(
        run_with(&in_function(body), true, true),
        in_function("  return list.map((x) => {\n    return x + 1;\n  });")
    );
}

#[test]
fn a_named_callback_stays() {
    assert_stays(
        "  return list.map(function named(x) {\n    return x;\n  });",
        true,
    );
}

#[test]
fn a_callback_using_this_stays() {
    assert_stays(
        "  return list.map(function (x) {\n    return this[x];\n  });",
        true,
    );
}

#[test]
fn a_constructed_callee_argument_stays() {
    assert_stays("  return new Thing(function () {});", true);
}

#[test]
fn a_callback_a_local_callee_constructs_stays() {
    assert_stays(
        "  function q(a) {\n    return new a();\n  }\n  return q(function () {});",
        true,
    );
}

#[test]
fn a_callback_whose_prototype_a_local_callee_reads_stays() {
    assert_stays(
        "  function q(a) {\n    return a.prototype;\n  }\n  return q(function () {});",
        true,
    );
}

#[test]
fn a_callback_a_local_callee_stores_stays() {
    assert_stays(
        "  const q = (a) => {\n    r = a;\n  };\n  return q(function () {});",
        true,
    );
}

#[test]
fn a_callback_a_local_callee_constructs_through_call_stays() {
    assert_stays(
        "  function q(a, b) {\n    return new b();\n  }\n  return q.call(null, 1, function () {});",
        true,
    );
}

#[test]
fn a_callback_a_local_callee_reads_through_arguments_stays() {
    assert_stays(
        "  function q() {\n    return new arguments[0]();\n  }\n  return q(function () {});",
        true,
    );
}

#[test]
fn a_callback_a_local_callee_only_calls_becomes_an_arrow() {
    let body =
        "  function q(a) {\n    return a();\n  }\n  return q(function () {\n    return 1;\n  });";
    assert_eq!(
        run_with(&in_function(body), true, true),
        in_function(
            "  function q(a) {\n    return a();\n  }\n  return q(() => {\n    return 1;\n  });"
        )
    );
}

#[test]
fn a_callback_a_local_callee_hands_to_a_constructing_callee_stays() {
    assert_stays(
        "  function r(b) {\n    return new b();\n  }\n  function q(a) {\n    return r(a);\n  }\n  return q(function () {});",
        true,
    );
}

#[test]
fn a_callback_a_local_callee_hands_to_unknown_code_becomes_an_arrow() {
    let body = "  function q(a) {\n    return list.map(a);\n  }\n  return q(function () {\n    return 1;\n  });";
    assert_eq!(
        run_with(&in_function(body), true, true),
        in_function(
            "  function q(a) {\n    return list.map(a);\n  }\n  return q(() => {\n    return 1;\n  });"
        )
    );
}

#[test]
fn a_callback_a_local_callee_hands_to_reflect_construct_stays() {
    assert_stays(
        "  function q(a) {\n    return Reflect.construct(a, []);\n  }\n  return q(function () {});",
        true,
    );
}

#[test]
fn a_callback_whose_length_a_local_callee_reads_becomes_an_arrow() {
    let body = "  function q(a) {\n    return a.length + a();\n  }\n  return q(function (x) {\n    return x;\n  });";
    assert_eq!(
        run_with(&in_function(body), true, true),
        in_function(
            "  function q(a) {\n    return a.length + a();\n  }\n  return q((x) => {\n    return x;\n  });"
        )
    );
}

#[test]
fn a_callback_to_a_bound_constructing_callee_stays() {
    assert_stays(
        "  function q(a, b) {\n    return new b();\n  }\n  return q.bind(null, 1)(function () {});",
        true,
    );
}

const TRAP: &str = "  const g = function () {\n    while (true) {}\n  };\n  return g();";
const TRAP_ARROW: &str = "  const g = () => {\n    while (true) {}\n  };\n  return g();";

fn debug_protection(before: &str, attempt: &str, trap: &str) -> String {
    let trap = trap.replace('\n', "\n  ");
    format!(
        "function outer(a) {{\n{before}  function check(n) {{\n  {trap}\n  }}\n  try {{\n{attempt}\n  }} catch (e) {{}}\n}}"
    )
}

const HANDED_OUT: [(&str, &str, &str); 11] = [
    ("as emitted", "", "    if (a) {\n      return check;\n    } else {\n      check(0);\n    }"),
    ("behind a declaration", "  const k = s;\n", "    if (a) {\n      return check;\n    } else {\n      check(0);\n    }"),
    ("beside another function", "  function k(x, y) {\n    return s(y, x);\n  }\n", "    if (a) {\n      return check;\n    }\n    check(0);"),
    ("inside an injected branch", "", "    if (a) {\n      if (s(1) === \"x\") {\n        return check;\n      } else {\n        return t;\n      }\n    } else {\n      check(0);\n    }"),
    ("in a later branch", "", "    if (s(1) !== \"x\") {\n      t(\"0\");\n    } else if (a) {\n      return check;\n    } else {\n      check(0);\n    }"),
    ("under a negated test", "", "    if (!a) {\n      check(0);\n    } else {\n      return check;\n    }"),
    ("in a conditional", "", "    if (a) {\n      return s(1) === \"x\" ? t : check;\n    } else {\n      check(0);\n    }"),
    ("in the first arm of a conditional", "", "    if (a) {\n      return s(1) === \"x\" ? check : t;\n    }\n    check(0);"),
    ("in nested conditionals", "", "    return a ? s(1) ? t : s(2) ? check : s : check(0);"),
    ("in a nested try", "", "    try {\n      if (a) {\n        return check;\n      }\n    } catch (e) {}\n    check(0);"),
    ("in a later step of a return", "", "    if (a) {\n      return s(1), check;\n    }\n    check(0);"),
];

#[test]
fn a_debug_protection_whose_checker_is_handed_out_keeps_its_functions() {
    for (shape, before, attempt) in HANDED_OUT {
        let source = debug_protection(before, attempt, TRAP);
        for unsafe_transforms in [false, true] {
            assert_eq!(
                run_with(&source, unsafe_transforms, true),
                source,
                "{shape}"
            );
        }
    }
}

#[test]
fn a_function_that_never_hands_out_its_checker_is_not_a_debug_protection() {
    let attempts = [
        ("calls it", "    check(a);"),
        ("returns a call", "    return check(a);"),
        ("returns something else", "    return t;"),
        (
            "returned by a nested function",
            "    t(function () {\n      this.x = 1;\n      return check;\n    });",
        ),
    ];
    for (shape, attempt) in attempts {
        let source = debug_protection("", attempt, TRAP);
        let expected = debug_protection("", attempt, TRAP_ARROW);
        assert_eq!(run_with(&source, false, true), expected, "{shape}");
    }
}

#[test]
fn a_checker_handed_out_without_a_catch_is_not_a_debug_protection() {
    let guarded = debug_protection("", "    return check;", TRAP);
    let plain = |source: String| source.replace("catch (e) {}", "finally {}");
    let expected = debug_protection("", "    return check;", TRAP_ARROW);
    assert_eq!(run_with(&plain(guarded), false, true), plain(expected));
}

#[test]
fn a_callback_inside_a_handed_out_checker_stays_under_unsafe() {
    let trap = "  return [0].map(function () {\n    while (true) {}\n  });";
    let source = debug_protection("", "    return check;", trap);
    assert_eq!(run_with(&source, true, true), source);
    let kept = debug_protection("", "    return t;", trap);
    let arrow = trap.replace("function ()", "() =>");
    let expected = debug_protection("", "    return t;", &arrow);
    assert_eq!(run_with(&kept, true, true), expected);
}

#[test]
fn a_conditional_that_only_tests_or_calls_the_checker_is_not_a_debug_protection() {
    for attempt in ["    return check ? t : s;", "    return a ? check(1) : t;"] {
        let source = debug_protection("", attempt, TRAP);
        let expected = debug_protection("", attempt, TRAP_ARROW);
        assert_eq!(run_with(&source, false, true), expected, "{attempt}");
    }
}
