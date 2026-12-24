use untwist_core::guard_shape::{source_readers, SourceReaders};
use untwist_core::semantic::{assume_shared_globals, SharedGlobals};

const CONTROLLER_ONE_LINE: &str = "var c = function () {
  var f = true;
  return function (t, fn) {
    var r = f ? function () {if (fn) {var x = fn.apply(t, arguments);fn = null;return x;}} : function () {};
    f = false;
    return r;
  };
}();
";

const CONTROLLER_ACROSS_LINES: &str = "var c = function () {
  var f = true;
  return function (t, fn) {
    var r = f ? function () {
      if (fn) {
        var x = fn.apply(t, arguments);
        fn = null;
        return x;
      }
    } : function () {};
    f = false;
    return r;
  };
}();
";

const READER: &str = "var n = c(this, function () {
  return n.toString().search(\"(((.+)+)+)+$\").toString().constructor(n).search(\"(((.+)+)+)+$\");
});
n();
";

const ENCODED_READER: &str = "var n = c(this, () => {
  if (n[k(1)]()[k(2)]()[k(3)](\"\\n\") !== -1) {
    return;
  }
  return n[k(2)]()[k(4)](D[k(5)])[k(2)]()[k(6)](n)[k(4)](D[k(5)]);
});
n();
";

#[test]
fn a_reader_whose_target_prints_on_one_line_is_guarded() {
    let code = format!("{CONTROLLER_ONE_LINE}{READER}");
    assert_eq!(source_readers(&code), SourceReaders::Guarded);
}

#[test]
fn a_reader_whose_target_prints_across_lines_is_unguarded() {
    let code = format!("{CONTROLLER_ACROSS_LINES}{READER}");
    assert_eq!(source_readers(&code), SourceReaders::Unguarded);
}

#[test]
fn an_encoded_arrow_reader_is_seen() {
    let code = format!("{CONTROLLER_ACROSS_LINES}{ENCODED_READER}");
    assert_eq!(source_readers(&code), SourceReaders::Unguarded);
    let code = format!("{CONTROLLER_ONE_LINE}{ENCODED_READER}");
    assert_eq!(source_readers(&code), SourceReaders::Guarded);
}

#[test]
fn a_reader_whose_controller_is_not_found_is_unguarded() {
    let code = format!("function c(t, fn) {{\n  return fn;\n}}\n{READER}");
    assert_eq!(source_readers(&code), SourceReaders::Unguarded);
}

#[test]
fn a_controller_called_where_it_is_built_is_resolved() {
    let built = |controller: &str| {
        let callee = controller
            .trim_end()
            .trim_start_matches("var c = ")
            .trim_end_matches(';');
        READER.replacen("c(this,", &format!("({callee})(this,"), 1)
    };
    assert_eq!(
        source_readers(&built(CONTROLLER_ONE_LINE)),
        SourceReaders::Guarded
    );
    assert_eq!(
        source_readers(&built(CONTROLLER_ACROSS_LINES)),
        SourceReaders::Unguarded
    );
}

#[test]
fn a_program_without_a_reader_has_none() {
    assert_eq!(source_readers(CONTROLLER_ACROSS_LINES), SourceReaders::None);
    let short = "var n = c(this, function () {\n  return n.toString().length;\n});\n";
    assert_eq!(
        source_readers(&format!("{CONTROLLER_ACROSS_LINES}{short}")),
        SourceReaders::None
    );
    let other = "var n = c(this, function () {\n  return m.toString().search(r).toString().constructor(m);\n});\n";
    assert_eq!(
        source_readers(&format!("{CONTROLLER_ACROSS_LINES}{other}")),
        SourceReaders::None
    );
}

#[test]
fn a_reader_called_through_a_proxy_is_seen() {
    let proxied = READER.replacen("c(this,", "D.p(c, this,", 1);
    assert_eq!(
        source_readers(&format!("{CONTROLLER_ACROSS_LINES}{proxied}")),
        SourceReaders::Unguarded
    );
    assert_eq!(
        source_readers(&format!("{CONTROLLER_ONE_LINE}{proxied}")),
        SourceReaders::Guarded
    );
}

#[test]
fn the_older_constructor_test_reader_is_seen() {
    let older = "var n = c(this, function () {
  var Q = function () {
    return !Q.constructor(\"return /\" + this + \"/\")().constructor(\"^([^ ]+( +[^ ]+)+)+[^ ]}\").test(n);
  };
  return Q();
});
n();
";
    assert_eq!(
        source_readers(&format!("{CONTROLLER_ACROSS_LINES}{older}")),
        SourceReaders::Unguarded
    );
    assert_eq!(
        source_readers(&format!("{CONTROLLER_ONE_LINE}{older}")),
        SourceReaders::Guarded
    );
}

#[test]
fn a_function_that_adds_its_own_name_to_a_string_is_a_reader() {
    let across = "var F = function (s) {\n  var a = \"\";\n  var c = a + F;\n  return c.charCodeAt(s);\n};\n";
    assert_eq!(source_readers(across), SourceReaders::Unguarded);
    let with_reader = format!("{across}{CONTROLLER_ONE_LINE}{READER}");
    assert_eq!(source_readers(&with_reader), SourceReaders::Unguarded);
    let one_line = "var F = function (s) {var a = \"\";var c = a + F;return c.charCodeAt(s);};\n";
    let with_reader = format!("{one_line}{CONTROLLER_ONE_LINE}{READER}");
    assert_eq!(source_readers(&with_reader), SourceReaders::Guarded);
}

#[test]
fn a_self_read_behind_the_line_break_escape_is_not_a_reader() {
    let escaped = "var F = function (s) {\n  var a = \"\";\n  var c = a + F;\n  var z = (\"\" + function () {\n    return 0;\n  }).indexOf(\"\\n\") !== -1;\n  return z || c.charCodeAt(s);\n};\n";
    let with_reader = format!("{escaped}{CONTROLLER_ONE_LINE}{READER}");
    assert_eq!(source_readers(&with_reader), SourceReaders::Guarded);
}

#[test]
fn a_reader_that_checks_the_escaped_spelling_of_a_bait_is_unguarded() {
    let old = "var n = c(this, function () {\n  var a = function () {return \"window\";};\n  var t = function () {\n    return new RegExp(\"(\\\\\\\\[x|u](\\\\w){2,4})+\").test(a.toString());\n  };\n  t();\n});\nn();\n";
    assert_eq!(
        source_readers(&format!("{CONTROLLER_ONE_LINE}{old}")),
        SourceReaders::Unguarded
    );
}

fn scoped(controller: &str) -> String {
    format!("function other() {{\n{controller}return c;\n}}\n")
}

#[test]
fn a_same_named_controller_in_another_scope_does_not_guard_the_reader() {
    let code = format!(
        "{}{CONTROLLER_ACROSS_LINES}{READER}",
        scoped(CONTROLLER_ONE_LINE)
    );
    assert_eq!(source_readers(&code), SourceReaders::Unguarded);
    let code = format!(
        "{}{CONTROLLER_ONE_LINE}{READER}",
        scoped(CONTROLLER_ACROSS_LINES)
    );
    assert_eq!(source_readers(&code), SourceReaders::Guarded);
}

#[test]
fn a_reassigned_controller_is_unguarded() {
    let reassigned = "c = function (t, fn) {\n  return function () {\n    return fn.apply(t, arguments);\n  };\n};\n";
    let code = format!("{CONTROLLER_ONE_LINE}{reassigned}{READER}");
    assert_eq!(source_readers(&code), SourceReaders::Unguarded);
    let updated = format!("{CONTROLLER_ONE_LINE}c += 1;\n{READER}");
    assert_eq!(source_readers(&updated), SourceReaders::Unguarded);
    let declared_twice = format!("{CONTROLLER_ONE_LINE}var c = c;\n{READER}");
    assert_eq!(source_readers(&declared_twice), SourceReaders::Unguarded);
}

#[test]
fn a_controller_assigned_once_after_a_bare_declaration_is_resolved() {
    let assigned = CONTROLLER_ONE_LINE.replacen("var c = ", "var c;\nc = ", 1);
    assert_eq!(
        source_readers(&format!("{assigned}{READER}")),
        SourceReaders::Guarded
    );
}

#[test]
fn a_controller_bound_as_a_parameter_is_unguarded() {
    let code = format!(
        "function run(c) {{\n{READER}}}\nrun({});\n",
        CONTROLLER_ONE_LINE
            .trim_start_matches("var c = ")
            .trim_end()
            .trim_end_matches(';')
    );
    assert_eq!(source_readers(&code), SourceReaders::Unguarded);
}

#[test]
fn a_controller_with_two_targets_needs_both_on_one_line() {
    let two = |second: &str| {
        format!(
            "var c = function () {{\n  var f = true;\n  return function (t, fn) {{\n    if (typeof t === \"number\") {{\n      var r = f ? function () {{if (fn) {{var x = fn.apply(t, arguments);fn = null;return x;}}}} : function () {{}};\n      f = false;\n      return r;\n    }} else {{\n      var q = f ? {second} : function () {{}};\n      f = false;\n      return q;\n    }}\n  }};\n}}();\n{READER}"
        )
    };
    let one_line = "function () {if (fn) {var y = fn.apply(t, arguments);fn = null;return y;}}";
    let across = "function () {\n        if (fn) {\n          var y = fn.apply(t, arguments);\n          fn = null;\n          return y;\n        }\n      }";
    assert_eq!(source_readers(&two(one_line)), SourceReaders::Guarded);
    assert_eq!(source_readers(&two(across)), SourceReaders::Unguarded);
}

#[test]
fn an_expression_arrow_reader_is_seen() {
    let arrow = "var n = c(this, () => n.toString().search(\"(((.+)+)+)+$\").toString().constructor(n).search(\"(((.+)+)+)+$\"));\nn();\n";
    assert_eq!(
        source_readers(&format!("{CONTROLLER_ACROSS_LINES}{arrow}")),
        SourceReaders::Unguarded
    );
    assert_eq!(
        source_readers(&format!("{CONTROLLER_ONE_LINE}{arrow}")),
        SourceReaders::Guarded
    );
}

#[test]
fn a_reader_with_a_trailing_argument_is_seen() {
    let extra = READER.replacen("\n});", "\n}, 0);", 1);
    assert_eq!(
        source_readers(&format!("{CONTROLLER_ACROSS_LINES}{extra}")),
        SourceReaders::Unguarded
    );
}

fn escaped_helper(escape: &str) -> String {
    format!("var F = function (s) {{\n  var a = \"\";\n  var c = a + F;\n  var z = (\"\" + {escape}).indexOf(\"\\n\") !== -1;\n  return z || c.charCodeAt(s);\n}};\n")
}

#[test]
fn an_escape_that_prints_on_one_line_leaves_the_self_read_live() {
    for escape in [
        "function () {}",
        "(() => 0)",
        "function () {return \"dev\";}",
    ] {
        assert_eq!(
            source_readers(&escaped_helper(escape)),
            SourceReaders::Unguarded,
            "{escape}"
        );
    }
    let one_line = "var F = function (s) {var a = \"\";var c = a + F;var z = (\"\" + function () {}).indexOf(\"\\n\") !== -1;return z || c.charCodeAt(s);};\n";
    assert_eq!(source_readers(one_line), SourceReaders::Guarded);
}

#[test]
fn a_self_read_through_an_assignment_is_seen() {
    let assigned =
        "var F = function (s) {\n  var a = \"\", c;\n  c = a + F;\n  return c.charCodeAt(s);\n};\n";
    assert_eq!(source_readers(assigned), SourceReaders::Unguarded);
}

#[test]
fn a_direct_eval_that_may_name_the_controller_unguards_it() {
    let harmless = format!("var host = eval(\"require;\");\n{CONTROLLER_ONE_LINE}{READER}");
    assert_eq!(source_readers(&harmless), SourceReaders::Guarded);
    let naming = format!("{CONTROLLER_ONE_LINE}eval(\"c = 1\");\n{READER}");
    assert_eq!(source_readers(&naming), SourceReaders::Unguarded);
    let computed = format!("{CONTROLLER_ONE_LINE}eval(text);\n{READER}");
    assert_eq!(source_readers(&computed), SourceReaders::Unguarded);
    let with = format!("{CONTROLLER_ONE_LINE}with (o) {{\n  x;\n}}\n{READER}");
    assert_eq!(source_readers(&with), SourceReaders::Unguarded);
}

#[test]
fn a_direct_eval_cannot_rewrite_a_const_controller_or_one_outside_its_scope() {
    let constant = CONTROLLER_ONE_LINE.replacen("var c = ", "const c = ", 1);
    let code = format!("{constant}eval(text);\n{READER}");
    assert_eq!(source_readers(&code), SourceReaders::Guarded);
    let elsewhere =
        format!("{CONTROLLER_ONE_LINE}function f(text) {{\n  return eval(text);\n}}\n{READER}");
    assert_eq!(source_readers(&elsewhere), SourceReaders::Unguarded);
    let walled = format!("function f(text) {{\n  return eval(text);\n}}\nfunction g() {{\n{CONTROLLER_ONE_LINE}{READER}}}\n");
    assert_eq!(source_readers(&walled), SourceReaders::Guarded);
}

const PATTERN_LOCK_ONE_LINE: &str = "(function(){var namedFunction=function(){const test=function(){const regExp=new RegExp(\"\\n\");return regExp[\"test\"](namedFunction)};if(test()){while(true){}}};return namedFunction()})();\n";

const PATTERN_LOCK_ACROSS_LINES: &str = "(function () {
  var namedFunction = function () {
    const test = () => {
      const regExp = new RegExp(\"\\n\");
      return regExp.test(namedFunction);
    };
    if (test()) {
      while (true) {}
    }
  };
  return namedFunction();
})();
";

#[test]
fn a_function_a_pattern_tests_is_a_source_reader() {
    assert_eq!(
        source_readers(PATTERN_LOCK_ONE_LINE),
        SourceReaders::Guarded
    );
    assert_eq!(
        source_readers(PATTERN_LOCK_ACROSS_LINES),
        SourceReaders::Unguarded
    );
}

#[test]
fn a_pattern_test_of_a_parameter_that_shadows_the_name_reads_no_source() {
    let code = "var r = function (r) {
  return /^Int8Array$/.test(r);
};
console.log(r(\"x\"));
";
    assert_eq!(source_readers(code), SourceReaders::None);
}

#[test]
fn a_pattern_test_through_a_key_that_is_not_a_literal_is_a_source_reader() {
    let code = "(function () {
  var namedFunction = function () {
    const test = function () {
      const regExp = new RegExp(A[0]);
      return regExp[A[1]](namedFunction);
    };
    if (test()) {
      while (A[2]) {}
    }
  };
  return namedFunction();
})();
";
    assert_eq!(source_readers(code), SourceReaders::Unguarded);
}

#[test]
fn a_pattern_test_of_an_alias_or_a_coerced_name_is_a_source_reader() {
    for test in [
        "var h = f;\n  return r.exec(h);",
        "return r.test.call(r, f);",
        "return r?.test(String(f));",
        "return (f + \"\").search(r);",
    ] {
        let code = format!("var f = () => {{\n  var r = /\\n/;\n  {test}\n}};\nf();\n");
        assert_eq!(source_readers(&code), SourceReaders::Unguarded, "{code}");
    }
}

#[test]
fn a_binding_of_the_same_name_in_a_nested_function_does_not_hide_the_pattern_test() {
    let code = "var f = function () {
  [1].forEach(function (f) {
    return f;
  });
  return /\\n/.test(f);
};
f();
";
    assert_eq!(source_readers(code), SourceReaders::Unguarded);
}

#[test]
fn a_pattern_test_of_a_nested_parameter_of_the_same_name_reads_no_source() {
    let code = "var f = function () {
  return [\"a\"].some(function (f) {
    return /\\n/.test(f);
  });
};
console.log(f());
";
    assert_eq!(source_readers(code), SourceReaders::None);
}

const ONE_LINE_TARGET: &str =
    "function () {if (fn) {var y = fn.apply(t, arguments);fn = null;return y;}}";
const ACROSS_LINES_TARGET: &str = "function () {
  if (fn) {
    var y = fn.apply(t, arguments);
    fn = null;
    return y;
  }
}";

fn choice(target: &str) -> String {
    format!("var q = f ? {target} : function () {{}};\nf = false;\nreturn q;\n")
}

fn nested(levels: usize, inner: String) -> String {
    (0..levels).fold(inner, |inner, level| match level % 3 {
        0 => format!("if (t !== {level}) {{\n{inner}}}\n"),
        1 => format!("if (t === {level}) {{\nt = 0;\n}} else {{\n{inner}}}\n"),
        _ => format!("{{\n{inner}}}\n"),
    })
}

fn controller(body: &str) -> String {
    format!("var c = function () {{\nvar f = true;\nreturn function (t, fn) {{\n{body}}};\n}}();\n")
}

fn beside_a_decoy(body: &str) -> String {
    let decoy = choice(ONE_LINE_TARGET);
    controller(&format!("if (t === 9) {{\n{decoy}}} else {{\n{body}}}\n"))
}

#[test]
fn a_choice_below_many_branches_is_found() {
    for levels in [4, 5, 6, 40] {
        let deep = |target: &str| controller(&nested(levels, choice(target)));
        assert_eq!(
            source_readers(&format!("{}{READER}", deep(ONE_LINE_TARGET))),
            SourceReaders::Guarded,
            "{levels}"
        );
        assert_eq!(
            source_readers(&format!("{}{READER}", deep(ACROSS_LINES_TARGET))),
            SourceReaders::Unguarded,
            "{levels}"
        );
    }
}

#[test]
fn a_matching_decoy_does_not_guard_a_deeper_choice_across_lines() {
    let body = nested(6, choice(ACROSS_LINES_TARGET));
    let code = format!("{}{READER}", beside_a_decoy(&body));
    assert_eq!(source_readers(&code), SourceReaders::Unguarded);
}

#[test]
fn a_matching_decoy_does_not_guard_a_choice_in_a_switch() {
    let flattened = |target: &str| {
        beside_a_decoy(&format!(
            "switch (t) {{\ndefault:\nvar q = f ? {target} : function () {{}};\n}}\nf = false;\nreturn q;\n"
        ))
    };
    let across = format!("{}{READER}", flattened(ACROSS_LINES_TARGET));
    assert_eq!(source_readers(&across), SourceReaders::Unguarded);
    let one_line = format!("{}{READER}", flattened(ONE_LINE_TARGET));
    assert_eq!(source_readers(&one_line), SourceReaders::Guarded);
}

#[test]
fn a_choice_copied_into_the_reader_itself_does_not_unguard_it() {
    let copy = choice(ACROSS_LINES_TARGET);
    let reader = READER.replacen(
        "function () {\n",
        &format!("function () {{\nif (k(1) === k(2)) {{\n{copy}}}\n"),
        1,
    );
    let code = format!("{CONTROLLER_ONE_LINE}{reader}");
    assert_eq!(source_readers(&code), SourceReaders::Guarded);
}

const JOINED_DECOY: &str = "if (typeof t === \"number\") {
      var r = f ? function () {if (fn) {var x = fn.apply(t, arguments);fn = null;return x;}} : function () {};
      f = false;
      return r;
    }
";

const TARGET_ACROSS_LINES: &str = "function () {
      if (fn) {
        var y = fn.apply(t, arguments);
        fn = null;
        return y;
      }
    }";

const TARGET_ON_ONE_LINE: &str =
    "function () {if (fn) {var y = fn.apply(t, arguments);fn = null;return y;}}";

const RETURNED_IN_ANOTHER_FORM: [(&str, &str); 29] = [
    (
        "if/else assignment",
        "var q;\nif (f) {\nq = TARGET;\n} else {\nq = function () {};\n}\nf = false;\nreturn q;",
    ),
    (
        "returned from if/else",
        "var k = f;\nf = false;\nif (k) {\nreturn TARGET;\n} else {\nreturn function () {};\n}",
    ),
    (
        "logical operators",
        "var q = f && TARGET || function () {};\nf = false;\nreturn q;",
    ),
    ("nullish operator", "return null ?? TARGET;"),
    ("sequence", "return f = false, TARGET;"),
    ("parentheses", "return (TARGET);"),
    (
        "negated test",
        "var q = !f ? function () {} : TARGET;\nf = false;\nreturn q;",
    ),
    (
        "arrow as the empty side",
        "var q = f ? TARGET : () => {};\nf = false;\nreturn q;",
    ),
    (
        "bare return as the empty side",
        "var q = f ? TARGET : function () { return; };\nf = false;\nreturn q;",
    ),
    (
        "copied between variables",
        "var a = TARGET;\nvar b = a;\nvar q = b;\nreturn q;",
    ),
    ("held in an object", "var o = { q: TARGET };\nreturn o.q;"),
    ("handed back by a call", "return Object(TARGET);"),
    (
        "written by a nested function",
        "var q;\n(function () {q = TARGET;})();\nreturn q;",
    ),
    ("written with ||=", "var q;\nq ||= TARGET;\nreturn q;"),
    ("written with &&=", "var q = 1;\nq &&= TARGET;\nreturn q;"),
    ("written with ??=", "var q;\nq ??= TARGET;\nreturn q;"),
    (
        "written by a destructuring declaration",
        "var { q } = { q: TARGET };\nreturn q;",
    ),
    (
        "written by a destructuring assignment",
        "var q;\n[q] = [TARGET];\nreturn q;",
    ),
    (
        "written by a default value",
        "var { q = TARGET } = {};\nreturn q;",
    ),
    (
        "written by a for-of head",
        "for (var q of [TARGET]) {}\nreturn q;",
    ),
    (
        "written by a for-in head",
        "var q;\nvar z = TARGET;\nfor (q in { a: 1 }) {}\nreturn q;",
    ),
    (
        "written by a second var",
        "var q = 1;\nvar q = TARGET;\nreturn q;",
    ),
    ("a returned assignment", "var q;\nreturn q = TARGET;"),
    ("returned from try", "try {\nreturn TARGET;\n} catch (x) {}"),
    (
        "returned from catch",
        "try {\nx();\n} catch (x) {\nreturn TARGET;\n}",
    ),
    (
        "returned from finally",
        "try {} finally {\nreturn TARGET;\n}",
    ),
    (
        "returned from a switch",
        "switch (f) {\ncase true:\nreturn TARGET;\n}",
    ),
    ("returned from a loop", "while (f) {\nreturn TARGET;\n}"),
    ("returned from a label", "out: {\nreturn TARGET;\n}"),
];

const INJECTED: [(&str, &str); 7] = [
    ("callback handed to a call", "if (!fn) {\n  k(c, this, function () {\n    var r = new RegExp(\"function *\");\n    r.test(k(\"init\"));\n  })();\n}"),
    ("receiver of a member", "if (!fn) {\n  t = function () {\n    return true;\n  }.constructor(\"debugger\").call(\"action\");\n}"),
    ("added to a string", "if (!fn) {\n  t = \"\" + function () {\n    return 0;\n  };\n}"),
    ("local variable", "if (!fn) {\n  var z = function () {\n    var g;\n    try {\n      g = Function(\"return this\")();\n    } catch (x) {\n      g = window;\n    }\n    return g;\n  };\n  z();\n}"),
    ("returned function", "if (!fn) {\n  return function (a) {\n    return a;\n  };\n}"),
    ("returned call", "if (!fn) {\n  return n.toString().search(\"x\").constructor(function () {\n    return 0;\n  });\n}"),
    ("call without the reset", "if (!fn) {\n  var z = function () {\n    return fn.apply(t, arguments);\n  };\n}"),
];

fn behind_a_decoy(choice: &str, target: &str) -> String {
    let choice = choice.replace("TARGET", target);
    format!("var c = function () {{\n  var f = true;\n  return function (t, fn) {{\n    {JOINED_DECOY}{choice}\n  }};\n}}();\n{READER}")
}

fn beside_a_joined_choice(statements: &str, target: &str) -> String {
    let statements = statements.replace("TARGET", target);
    let marker = "  return function (t, fn) {\n";
    CONTROLLER_ONE_LINE.replacen(marker, &format!("{marker}{statements}\n"), 1) + READER
}

#[test]
fn a_joined_choice_does_not_vouch_for_a_target_returned_in_another_form() {
    for (form, choice) in RETURNED_IN_ANOTHER_FORM {
        let across = behind_a_decoy(choice, TARGET_ACROSS_LINES);
        assert_eq!(source_readers(&across), SourceReaders::Unguarded, "{form}");
    }
}

#[test]
fn a_target_returned_in_another_form_on_one_line_stays_guarded() {
    for (form, choice) in RETURNED_IN_ANOTHER_FORM {
        let joined = behind_a_decoy(choice, TARGET_ON_ONE_LINE);
        assert_eq!(source_readers(&joined), SourceReaders::Guarded, "{form}");
    }
}

#[test]
fn a_returned_function_declaration_counts_like_an_expression() {
    let declared = TARGET_ACROSS_LINES.replacen("function ()", "function q()", 1);
    let code = behind_a_decoy(&format!("{declared}\nreturn q;"), "");
    assert_eq!(source_readers(&code), SourceReaders::Unguarded);
    let declared = TARGET_ON_ONE_LINE.replacen("function ()", "function q()", 1);
    let code = behind_a_decoy(&format!("{declared}\nreturn q;"), "");
    assert_eq!(source_readers(&code), SourceReaders::Guarded);
}

#[test]
fn an_injected_function_across_lines_leaves_the_controller_guarded() {
    for (shape, statements) in INJECTED {
        let code = beside_a_joined_choice(statements, "");
        assert_eq!(source_readers(&code), SourceReaders::Guarded, "{shape}");
    }
}

#[test]
fn a_minified_target_is_recognised_under_any_parameter_names() {
    let bodies = [
        "function () {\n  if (B) {\n    var r = B.apply(A, arguments);\n    return B = null, r;\n  }\n}",
        "function () {\n  if (B) {\n    var r = B[\"apply\"](A, arguments);\n    B = null;\n    return r;\n  }\n}",
        "function () {\n  var r;\n  return B ? (r = B.apply(A, arguments), B = null, r) : void 0;\n}",
        "function () {\n  if (B) {\n    var r = B[k(1)](A, arguments);\n    return (B = null), r;\n  }\n}",
    ];
    let named = |body: &str, caller: &str, callee: &str| {
        let body = body.replace('A', caller).replace('B', callee);
        let code = behind_a_decoy("if (f) {\nreturn TARGET;\n}", &body);
        let (head, reader) = code.split_once("var n = ").unwrap();
        let head = head
            .replace("(t, fn)", &format!("({caller}, {callee})"))
            .replace("typeof t", &format!("typeof {caller}"))
            .replace("if (fn)", &format!("if ({callee})"))
            .replace("fn.apply(t,", &format!("{callee}.apply({caller},"))
            .replace("fn = null", &format!("{callee} = null"));
        format!("{head}var n = {reader}")
    };
    for body in bodies {
        for (caller, callee) in [("t", "fn"), ("n", "e"), ("_0x1a", "_0x2b")] {
            let across = named(body, caller, callee);
            assert_eq!(
                source_readers(&across),
                SourceReaders::Unguarded,
                "{across}"
            );
            let joined = named(&body.replace('\n', " "), caller, callee);
            assert_eq!(source_readers(&joined), SourceReaders::Guarded, "{joined}");
        }
    }
}

#[test]
fn a_function_across_lines_beside_the_handed_out_one_leaves_it_guarded() {
    let beside = CONTROLLER_ONE_LINE.replacen(
        "var f = true;",
        "var f = true;\n  var g = function () {\n    return 1;\n  };",
        1,
    );
    assert_eq!(
        source_readers(&format!("{beside}{READER}")),
        SourceReaders::Guarded
    );
}

const INJECTED_COPY: &str = "if (t === \"x\") {\n  var q = FLAG ? function () {\n    if (g) {\n      var y = h.apply(j, arguments);\n      g = null;\n      return y;\n    }\n  } : function () {};\n  z = false;\n  return q;\n}";

#[test]
fn an_injected_copy_whose_flag_is_bound_nowhere_does_not_unguard_the_controller() {
    let code = beside_a_joined_choice(&INJECTED_COPY.replace("FLAG", "_0x3d368f"), "");
    assert_eq!(source_readers(&code), SourceReaders::Guarded, "{code}");
}

#[test]
fn a_copy_whose_flag_is_bound_anywhere_still_counts() {
    let copy = beside_a_joined_choice(&INJECTED_COPY.replace("FLAG", "w"), "");
    for bound in [
        format!("var w = true;\n{copy}"),
        format!("{copy}\nvar w;"),
        format!("w = true;\n{copy}"),
        format!("for (w in o);\n{copy}"),
        format!("[w] = o;\n{copy}"),
        copy.replacen("var f = true;", "var f = true, w = true;", 1),
        copy.replacen("if (t ===", "var w = true;\nif (t ===", 1),
    ] {
        assert_eq!(source_readers(&bound), SourceReaders::Unguarded, "{bound}");
    }
}

#[test]
fn a_copy_with_a_free_flag_still_counts_when_code_could_declare_it() {
    let copy = beside_a_joined_choice(&INJECTED_COPY.replace("FLAG", "w"), "");
    for extra in [
        "eval(\"var w = true\");",
        "eval(k);",
        "with (o) {\n  k();\n}",
    ] {
        let code = format!("{extra}\n{copy}");
        assert_eq!(source_readers(&code), SourceReaders::Unguarded, "{code}");
    }
}

#[test]
fn an_injected_copy_whose_free_flag_is_only_ever_switched_off_does_not_count() {
    for off in ["false", "!1", "null", "void 0", "0"] {
        let copy = INJECTED_COPY
            .replace("FLAG", "w")
            .replace("z = false", &format!("w = {off}"));
        let code = beside_a_joined_choice(&copy, "");
        assert_eq!(source_readers(&code), SourceReaders::Guarded, "{code}");
    }
}

#[test]
fn a_copy_whose_free_flag_may_be_switched_on_still_counts() {
    let copy = INJECTED_COPY
        .replace("FLAG", "w")
        .replace("z = false", "w = false");
    let copy = beside_a_joined_choice(&copy, "");
    for on in [
        "w = true;",
        "w = k();",
        "w = undefined;",
        "w ||= true;",
        "w++;",
        "[w] = o;",
        "for (w of o);",
        "eval(k);",
        "window.w = true;",
        "window[\"w\"] = true;",
        "Object.defineProperty(window, \"w\", { value: true });",
        "Object.assign(window, { w: true });",
    ] {
        let code = format!("{copy}\n{on}");
        assert_eq!(source_readers(&code), SourceReaders::Unguarded, "{code}");
    }
}

const NESTED_CHOICE_WITH_A_FLAG_FROM_ELSEWHERE: &str = "if (typeof t === \"object\") {\n  return function (u, g) {\n    var q = zz ? function () {\n      if (g) {\n        var y = g.apply(u, arguments);\n        g = null;\n        return y;\n      }\n    } : function () {};\n    return q;\n  }(t, fn);\n}";

#[test]
fn known_gap_a_flag_declared_in_another_script_is_not_seen() {
    let second = beside_a_joined_choice(NESTED_CHOICE_WITH_A_FLAG_FROM_ELSEWHERE, "");
    assert_eq!(source_readers(&second), SourceReaders::Guarded);
    let together = format!("let zz = true;\n{second}");
    assert_eq!(source_readers(&together), SourceReaders::Unguarded);
}

#[test]
fn known_gap_a_target_that_forwards_in_another_way_is_not_recognised() {
    let bodies = [
        "function () {\n  if (fn) {\n    var r = fn.call(t, ...arguments);\n    fn = null;\n    return r;\n  }\n}",
        "function () {\n  if (fn) {\n    var k = fn;\n    fn = null;\n    return k.apply(t, arguments);\n  }\n}",
    ];
    for body in bodies {
        let code = behind_a_decoy("if (f) {\nreturn TARGET;\n}", body);
        assert_eq!(source_readers(&code), SourceReaders::Guarded, "{code}");
    }
}

const OLD_PATTERN_READER: &str = "var n = c(this, function () {
  return e[k(1)](function () {
    return !new x[k(2)](f[k(3)])[k(4)](n);
  });
});
n();
";

fn handed_out_at_once(target: &str) -> [(&'static str, String); 6] {
    let choice = format!("q = f ? {target} : function () {{}}, f = !1, q");
    [
        (
            "after a declaration",
            controller(&format!("var q;\nreturn {choice};\n")),
        ),
        (
            "in a branch without a block",
            controller(&format!("var q;\nif (t !== 4) return {choice};\nz(t);\n")),
        ),
        (
            "in nested branches",
            controller(&format!(
                "var q;\n{}",
                nested(6, format!("return {choice};\n"))
            )),
        ),
        (
            "behind other steps",
            controller(&format!("var q;\nreturn k(1), k(2), {choice};\n")),
        ),
        (
            "in a conditional",
            controller(&format!("var q;\nreturn k(1) ? t : ({choice});\n")),
        ),
        (
            "in an arrow controller",
            format!("var c = (() => {{\nif (!k(1)) {{\nlet f = !0;\nreturn function (t, fn) {{\nvar q;\nreturn {choice};\n}};\n}}\n}})();\n"),
        ),
    ]
}

#[test]
fn a_choice_handed_out_in_one_return_is_recognised() {
    for (one, across) in handed_out_at_once(ONE_LINE_TARGET)
        .into_iter()
        .zip(handed_out_at_once(ACROSS_LINES_TARGET))
    {
        let guarded = source_readers(&format!("{}{READER}", one.1));
        assert_eq!(guarded, SourceReaders::Guarded, "{}", one.0);
        let unguarded = source_readers(&format!("{}{READER}", across.1));
        assert_eq!(unguarded, SourceReaders::Unguarded, "{}", across.0);
    }
}

#[test]
fn a_reader_that_tests_a_new_pattern_is_seen() {
    let across = format!("{CONTROLLER_ACROSS_LINES}{OLD_PATTERN_READER}");
    assert_eq!(source_readers(&across), SourceReaders::Unguarded);
    let one_line = format!("{CONTROLLER_ONE_LINE}{OLD_PATTERN_READER}");
    assert_eq!(source_readers(&one_line), SourceReaders::Guarded);
}

#[test]
fn a_method_of_a_new_object_that_takes_another_name_reads_no_source() {
    let reader = OLD_PATTERN_READER.replace("[k(4)](n)", "[k(4)](m)");
    let code = format!("{CONTROLLER_ACROSS_LINES}{reader}");
    assert_eq!(source_readers(&code), SourceReaders::None);
}

fn folded(result: &str, flag_reset: &str, callee_reset: &str, target: &str) -> String {
    let target = target.replace("fn = null", &format!("fn = {callee_reset}"));
    let step = format!("return q = f ? {target} : function () {{}}, f = {flag_reset}, q;\n");
    match result {
        "declared" => controller(&format!("var q;\n{step}")),
        "a parameter" => controller(&step).replace("(t, fn)", "(t, fn, q)"),
        _ => format!("var q;\n{}", controller(&step)),
    }
}

#[test]
fn a_folded_hand_out_is_recognised_whatever_its_resets_and_result() {
    let resets = ["!1", "false", "null", "void 0", "undefined", "0"];
    for result in ["declared", "a parameter", "outer"] {
        for flag_reset in resets {
            for callee_reset in ["null", "void 0", "undefined"] {
                let shape = format!("{result}, {flag_reset}, {callee_reset}");
                let code = |target| {
                    let controller = folded(result, flag_reset, callee_reset, target);
                    source_readers(&format!("{controller}{READER}"))
                };
                assert_eq!(code(ONE_LINE_TARGET), SourceReaders::Guarded, "{shape}");
                assert_eq!(
                    code(ACROSS_LINES_TARGET),
                    SourceReaders::Unguarded,
                    "{shape}"
                );
            }
        }
    }
}

#[test]
fn a_choice_assigned_before_the_reset_and_the_return_is_recognised() {
    for (result, declaration, params) in [
        ("declared", "var q;\n", "(t, fn)"),
        (
            "declared with others",
            "var z = {}, q;\nz[k(1)] = k(2);\n",
            "(t, fn)",
        ),
        ("a parameter", "", "(t, fn, q)"),
        ("outer", "", "(t, fn)"),
    ] {
        for close in [
            "f = false;\nreturn q;\n",
            "f = null;\nreturn q;\n",
            "return f = !1, q;\n",
        ] {
            let code = |target: &str| {
                let steps = format!("q = f ? {target} : function () {{}};\n{close}");
                let body = format!("{declaration}if (k(1)) {{\n{steps}}}\n");
                source_readers(&format!(
                    "{}{READER}",
                    controller(&body).replace("(t, fn)", params)
                ))
            };
            let shape = format!("{result}, {close}");
            assert_eq!(code(ONE_LINE_TARGET), SourceReaders::Guarded, "{shape}");
            assert_eq!(
                code(ACROSS_LINES_TARGET),
                SourceReaders::Unguarded,
                "{shape}"
            );
        }
    }
}

#[test]
fn a_choice_assigned_to_something_else_than_the_returned_name_is_not_recognised() {
    for steps in [
        "z = f ? TARGET : function () {};\nf = false;\nreturn q;\n",
        "q += f ? TARGET : function () {};\nf = false;\nreturn q;\n",
        "q = f ? TARGET : function () {};\nf = true;\nreturn q;\n",
        "q = f ? TARGET : function () {};\nreturn q;\n",
    ] {
        let body = format!("var q, z;\n{}", steps.replace("TARGET", ONE_LINE_TARGET));
        let code = format!("{}{READER}", controller(&body));
        assert_eq!(source_readers(&code), SourceReaders::Unguarded, "{steps}");
    }
}

fn reused(controller: &str, other: &str) -> SourceReaders {
    let controller = controller.replacen("var c = ", "c = ", 1);
    source_readers(&format!("var c;\n{controller}{READER}{other}\n"))
}

#[test]
fn a_controller_whose_variable_also_holds_plain_data_is_resolved() {
    for other in ["c = {};", "var c = {};", "c = [];", "c = 1;", "c = \"x\";"] {
        assert_eq!(
            reused(CONTROLLER_ONE_LINE, other),
            SourceReaders::Guarded,
            "{other}"
        );
        assert_eq!(
            reused(CONTROLLER_ACROSS_LINES, other),
            SourceReaders::Unguarded,
            "{other}"
        );
    }
    for other in [
        "c = k;",
        "c = k();",
        "c ||= {};",
        "[c] = o;",
        "c = function (a, b) {};",
    ] {
        assert_eq!(
            reused(CONTROLLER_ONE_LINE, other),
            SourceReaders::Unguarded,
            "{other}"
        );
    }
}

#[test]
fn a_dead_copy_in_a_controller_called_in_place_does_not_count() {
    let copy = INJECTED_COPY
        .replace("FLAG", "w")
        .replace("z = false", "w = false");
    let code = beside_a_joined_choice(&copy, "");
    let (controller, reader) = code.split_once("var n = c(").unwrap();
    let controller = controller.trim_end().trim_start_matches("var c = ");
    let controller = controller.trim_end_matches(';');
    let in_place = format!("var n = {controller}({reader}");
    assert_eq!(
        source_readers(&in_place),
        SourceReaders::Guarded,
        "{in_place}"
    );
    for on in ["w = true;", "eval(k);", "with (o) {\n  k();\n}"] {
        let code = format!("{in_place}\n{on}");
        assert_eq!(source_readers(&code), SourceReaders::Unguarded, "{code}");
    }
}

#[test]
fn a_copy_that_forwards_the_real_function_counts_even_if_its_flag_is_only_switched_off() {
    for (caller, callee) in [("t", "fn"), ("u", "g")] {
        let choice = format!("var q = w ? function () {{\n  if ({callee}) {{\n    var y = {callee}.apply({caller}, arguments);\n    {callee} = null;\n    return y;\n  }}\n}} : function () {{}};\nw = false;\nreturn q;\n");
        let copy = match callee {
            "fn" => format!("if (t === 1) {{\n{choice}}}\n"),
            _ => format!("if (t === 1) {{\n  return function (u, g) {{\n{choice}}}(t, fn);\n}}\n"),
        };
        let code = beside_a_joined_choice(&copy, "");
        assert_eq!(source_readers(&code), SourceReaders::Unguarded, "{code}");
    }
}

#[test]
fn a_reset_to_undefined_counts_only_for_the_global_one() {
    let reset = CONTROLLER_ONE_LINE.replace("fn = null", "fn = undefined");
    assert_ne!(reset, CONTROLLER_ONE_LINE);
    let plain = format!("{reset}{READER}");
    let in_place = {
        let controller = reset.trim_end().trim_start_matches("var c = ");
        let reader = READER.replacen(
            "c(this",
            &format!("{}(this", controller.trim_end_matches(';')),
            1,
        );
        reader
    };
    for code in [plain, in_place] {
        assert_eq!(source_readers(&code), SourceReaders::Guarded, "{code}");
        for shadowed in [
            format!("var undefined = 1;\n{code}"),
            format!("(function (undefined) {{\n{code}}})(1);"),
            format!("{code}undefined = 1;"),
            format!("{code}eval(k);"),
            format!("with (o) {{\n{code}}}"),
        ] {
            assert_eq!(
                source_readers(&shadowed),
                SourceReaders::Unguarded,
                "{shadowed}"
            );
        }
    }
    let null = format!("(function (undefined) {{\n{CONTROLLER_ONE_LINE}{READER}}})();");
    assert_eq!(source_readers(&null), SourceReaders::Guarded, "{null}");
}

#[test]
fn a_method_of_the_data_a_controller_variable_holds_is_not_a_controller() {
    let code = format!(
        "{CONTROLLER_ONE_LINE}c = {{}};\nc.m = k;\n{}",
        READER.replacen("c(this", "c.m(this", 1)
    );
    assert_eq!(source_readers(&code), SourceReaders::Unguarded, "{code}");
}

fn beside_a_foreign_copy(copy: &str, before: &str) -> String {
    let joined =
        format!("var q = f ? {ONE_LINE_TARGET} : function () {{}};\nf = false;\nreturn q;\n");
    controller(&format!(
        "{before}if (k(1)) {{\n{copy}}} else {{\n{joined}}}\n"
    ))
}

const FOREIGN_COPY: &str = "var x = f ? function () {\n  if (g) {\n    var y = g.apply(j, arguments);\n    g = null;\n    return y;\n  }\n} : function () {};\nf = false;\nreturn x;\n";

#[test]
fn a_copy_that_cannot_run_the_callback_does_not_count() {
    let code = format!("{}{READER}", beside_a_foreign_copy(FOREIGN_COPY, ""));
    assert_eq!(source_readers(&code), SourceReaders::Guarded, "{code}");
}

#[test]
fn a_copy_counts_when_the_callback_can_run_another_way() {
    let rows = [
        (FOREIGN_COPY.to_string(), "fn();\n"),
        (FOREIGN_COPY.to_string(), "g = fn;\n"),
        (FOREIGN_COPY.to_string(), "g = arguments[1];\n"),
        (FOREIGN_COPY.to_string(), "g = (() => arguments[1])();\n"),
        (FOREIGN_COPY.to_string(), "eval(k);\n"),
        (FOREIGN_COPY.replace("j, arguments", "fn, arguments"), ""),
        (FOREIGN_COPY.replace("(g)", "(fn)"), ""),
    ];
    for (copy, before) in rows {
        let code = format!("{}{READER}", beside_a_foreign_copy(&copy, before));
        assert_eq!(source_readers(&code), SourceReaders::Unguarded, "{code}");
    }
    let nested = format!("z = function () {{\n{FOREIGN_COPY}}};\n");
    let code = format!("{}{READER}", beside_a_foreign_copy("return t;\n", &nested));
    assert_eq!(source_readers(&code), SourceReaders::Unguarded, "{code}");
}

#[test]
fn a_copy_whose_flag_another_script_could_set_counts_when_it_can_run_the_callback() {
    let copy = FOREIGN_COPY
        .replace("f ? ", "w ? ")
        .replace("f = false", "w = false");
    let apart = format!("{}{READER}", beside_a_foreign_copy(&copy, ""));
    assert_eq!(source_readers(&apart), SourceReaders::Guarded, "{apart}");
    for before in ["g = fn;\n", "g = arguments[1];\n", "z = { g: fn };\n"] {
        let code = format!("{}{READER}", beside_a_foreign_copy(&copy, before));
        assert_eq!(source_readers(&code), SourceReaders::Unguarded, "{code}");
    }
}

#[test]
fn a_flag_another_input_writes_may_be_on() {
    let copy = beside_a_joined_choice(&INJECTED_COPY.replace("FLAG", "w"), "");
    assert_eq!(source_readers(&copy), SourceReaders::Guarded);
    let shared = SharedGlobals {
        foreign: ["w".to_string()].into_iter().collect(),
        ..SharedGlobals::default()
    };
    let _guard = assume_shared_globals(Some(shared));
    assert_eq!(source_readers(&copy), SourceReaders::Unguarded);
}

#[test]
fn a_choice_named_like_its_own_flag_stays_guarded() {
    let code = format!(
        "{}{READER}",
        controller(&format!(
            "var f = f ? {ONE_LINE_TARGET} : function () {{}};\nf = false;\nreturn f;\n"
        ))
    );
    assert_eq!(source_readers(&code), SourceReaders::Guarded, "{code}");
}

const REACHES_THE_ARGUMENTS: [&str; 8] = [
    "g = h.arguments[1];\n",
    "g = h[\"arguments\"][1];\n",
    "g = h[`arguments`][1];\n",
    "g = Reflect.get(h, \"arg\" + \"uments\")[1];\n",
    "const part = \"uments\";\ng = h[\"arg\" + part][1];\n",
    "({ arguments: z } = h);\n",
    "g = leak();\nfunction leak() {\n  return leak.caller;\n}\n",
    "g = leak[\"caller\"];\n",
];

#[test]
fn a_copy_counts_when_a_functions_arguments_are_read_through_the_function() {
    let hidden = FOREIGN_COPY
        .replace("f ? ", "w ? ")
        .replace("f = false", "w = false");
    for copy in [FOREIGN_COPY, hidden.as_str()] {
        for before in REACHES_THE_ARGUMENTS {
            let code = format!("{}{READER}", beside_a_foreign_copy(copy, before));
            assert_eq!(source_readers(&code), SourceReaders::Unguarded, "{code}");
        }
        let harmless = format!("{}{READER}", beside_a_foreign_copy(copy, "g = h.length;\n"));
        assert_eq!(
            source_readers(&harmless),
            SourceReaders::Guarded,
            "{harmless}"
        );
    }
}

#[test]
fn a_copy_counts_when_another_input_reads_a_functions_arguments() {
    let code = format!("{}{READER}", beside_a_foreign_copy(FOREIGN_COPY, ""));
    assert_eq!(source_readers(&code), SourceReaders::Guarded, "{code}");
    for name in ["arguments", "caller"] {
        let shared = SharedGlobals {
            keyed_elsewhere: [name.to_string()].into_iter().collect(),
            ..SharedGlobals::default()
        };
        let _guard = assume_shared_globals(Some(SharedGlobals {
            other_scripts: true,
            ..shared
        }));
        assert_eq!(source_readers(&code), SourceReaders::Unguarded, "{name}");
    }
}

fn called_in_place(code: &str) -> String {
    let (controller, reader) = code.split_once("var n = c(").unwrap();
    let controller = controller.trim_end().trim_start_matches("var c = ");
    format!("var n = {}({reader}", controller.trim_end_matches(';'))
}

#[test]
fn a_copy_whose_flag_a_host_defines_counts() {
    let copy = |flag: &str, off: &str| {
        let copy = INJECTED_COPY
            .replace("FLAG", flag)
            .replace("z = false", off);
        beside_a_joined_choice(&copy, "")
    };
    for flag in [
        "escape",
        "Math",
        "name",
        "status",
        "event",
        "top",
        "Temporal",
        "CloseEvent",
        "EventSource",
        "Storage",
        "URLPattern",
    ] {
        for off in ["z = false".to_string(), format!("{flag} = false")] {
            let code = copy(flag, &off);
            for code in [called_in_place(&code), code] {
                assert_eq!(source_readers(&code), SourceReaders::Unguarded, "{code}");
            }
        }
    }
    let own = copy("escapes", "escapes = false");
    for code in [called_in_place(&own), own] {
        assert_eq!(source_readers(&code), SourceReaders::Guarded, "{code}");
    }
}

#[test]
fn data_that_holds_more_than_literals_is_not_plain() {
    let good = CONTROLLER_ONE_LINE
        .trim_end()
        .trim_start_matches("var c = ")
        .trim_end_matches(';');
    let custom = "var c = function (t, fn) {\n  return function () {\n    if (fn) {\n      var z = fn;\n      fn = 0;\n      return z.apply(t, arguments);\n    }\n  };\n};\n";
    for holder in [format!("c = {{ d: {good} }};"), format!("c = [{good}];")] {
        assert_eq!(
            reused(custom, &holder),
            SourceReaders::Unguarded,
            "{holder}"
        );
    }
    for other in [
        "c = { a: k };",
        "c = { a: function () {} };",
        "c = { a() {} };",
        "c = { get a() { return 1; } };",
        "c = { ...o };",
        "c = { [k]: 1 };",
        "c = [() => 1];",
        "c = [...o];",
        "c = [[k()]];",
        "c = { a: { b: k } };",
    ] {
        assert_eq!(
            reused(CONTROLLER_ONE_LINE, other),
            SourceReaders::Unguarded,
            "{other}"
        );
    }
    for other in [
        "c = { a: 1, \"b\": [\"x\", null, , /r/], 3: { d: true } };",
        "c = [[], {}];",
    ] {
        assert_eq!(
            reused(CONTROLLER_ONE_LINE, other),
            SourceReaders::Guarded,
            "{other}"
        );
    }
}

#[test]
fn a_free_flag_that_text_or_an_unknown_key_may_set_counts() {
    let copy = INJECTED_COPY
        .replace("FLAG", "w")
        .replace("z = false", "w = false");
    let copy = beside_a_joined_choice(&copy, "");
    for on in [
        "globalThis[`w`] = true;",
        "globalThis[\"\" + \"w\"] = true;",
        "new Function(\"w = true\")();",
        "Function(\"w\" + \" = true\")();",
        "(0, eval)(\"w = true\");",
        "(0, eval)(k);",
        "var run = eval;\nrun(k);",
        "window.eval(k);",
        "Object.assign(globalThis, JSON.parse('{\"w\":true}'));",
        "globalThis[String.fromCharCode(119)] = true;",
        "window[k()] = true;",
        "this[k()] = true;",
    ] {
        for code in [called_in_place(&copy), copy.clone()] {
            let code = format!("{code}\n{on}");
            assert_eq!(source_readers(&code), SourceReaders::Unguarded, "{code}");
        }
    }
    for harmless in [
        "o[k()] = true;",
        "new Function(\"return this\")();",
        "k(\"ww\");",
    ] {
        let code = format!("{copy}\n{harmless}");
        assert_eq!(source_readers(&code), SourceReaders::Guarded, "{code}");
    }
}

const SAVED_COPY: &str = "if (g) {\nvar q = f ? function () {\n  if (g) {\n    var y = g.apply(t, arguments);\n    g = null;\n    return y;\n  }\n} : function () {};\nf = false;\nreturn q;\n}\n";

fn behind_a_wrapper(function: &str, returned: &str) -> String {
    let joined =
        format!("var r = f ? {ONE_LINE_TARGET} : function () {{}};\nf = false;\nreturn r;\n");
    let function = function.replace("BODY", &format!("{SAVED_COPY}{joined}"));
    format!(
        "var c = function () {{\nvar f = true;\nvar g;\n{function}\n{returned}\n}}();\n{READER}"
    )
}

#[test]
fn a_copy_counts_when_a_wrapper_can_keep_the_callback() {
    const NAMED: &str = "function h(t, fn) {\nBODY}";
    for (function, returned) in [
        (NAMED, "return function (a, b) { g = b; return h(a, b); };"),
        (NAMED, "return (a, b) => { g = b; return h(a, b); };"),
        (NAMED, "return (a, b) => (g = b, h(a, b));"),
        (NAMED, "return { m(a, b) { g = b; return h(a, b); } }.m;"),
        (
            NAMED,
            "return function (a, b) { return function (d, e) { g = e; return h(d, e); }(a, b); };",
        ),
        (NAMED, "return function (...a) { g = a[1]; return h(...a); };"),
        (NAMED, "return h.bind(null);"),
        (NAMED, "return k ? h : function (a, b) { g = b; return h(a, b); };"),
        (
            "var h = function (t, fn) {\nBODY};",
            "return function (a, b) { g = b; return h(a, b); };",
        ),
        (
            "",
            "var h;\nreturn h = function (t, fn) {\nBODY}, function (a, b) { g = b; return h(a, b); };",
        ),
        (
            "",
            "return function (a, b) { g = b; return function (t, fn) {\nBODY}(a, b); };",
        ),
        ("", "return function (t, fn, z = g = fn) {\nBODY};"),
    ] {
        let returned = returned.replace(
            "BODY",
            &format!("{SAVED_COPY}var r = f ? {ONE_LINE_TARGET} : function () {{}};\nf = false;\nreturn r;\n"),
        );
        let code = behind_a_wrapper(function, &returned);
        assert_eq!(source_readers(&code), SourceReaders::Unguarded, "{code}");
    }
}

#[test]
fn a_copy_in_the_function_a_controller_returns_does_not_count() {
    let handed = format!("function (t, fn) {{\n{SAVED_COPY}var r = f ? {ONE_LINE_TARGET} : function () {{}};\nf = false;\nreturn r;\n}}");
    for returned in [
        format!("return {handed};"),
        format!("return ({handed});"),
        format!("return k(), {handed};"),
        format!("if (k) {{\nreturn {handed};\n}}"),
        format!("return k ? {handed} : {handed};"),
        format!("switch (k) {{\ncase 1:\nreturn {handed};\n}}"),
    ] {
        let code = behind_a_wrapper("", &returned);
        assert_eq!(source_readers(&code), SourceReaders::Guarded, "{code}");
    }
}

fn two_controllers_with(readers: &str) -> String {
    let joined =
        format!("var r = f ? {ONE_LINE_TARGET} : function () {{}};\nf = false;\nreturn r;\n");
    let called = READER.trim_end().trim_end_matches("n();").trim_end();
    let own = called.trim_start_matches("var ");
    let keeping = called.replacen("c(this", "d(this", 1);
    let readers = readers
        .replace("KEEPING", keeping.trim_start_matches("var "))
        .replace("OWN", own);
    format!("var g;\nvar c = function () {{\nvar f = true;\nreturn function (t, fn) {{\n{SAVED_COPY}{joined}}};\n}}();\nvar d = function () {{\nvar f = true;\nfunction h(t, fn) {{\n{joined}}}\nreturn function (a, b) {{ g = b; return h(a, b); }};\n}}();\n{readers}\nn();\n")
}

#[test]
fn a_copy_counts_when_the_readers_variable_is_written_more_than_once() {
    for readers in [
        "var KEEPING\nvar OWN",
        "var KEEPING\nOWN",
        "var n;\nKEEPING\nOWN",
        "let n;\nKEEPING\nOWN",
        "KEEPING\nOWN",
        "var OWN\nn = k;",
        "var OWN\n[n] = k;",
        "var OWN\nn++;",
        "var OWN\nfunction n() {}",
        "var OWN\nfor (var n of k) {}",
        "(function (n) {\nOWN\n})(k);",
    ] {
        let code = two_controllers_with(readers);
        assert_eq!(source_readers(&code), SourceReaders::Unguarded, "{code}");
    }
    for readers in [
        "var OWN",
        "let OWN",
        "var n;\nOWN",
        "var n;\nvar OWN",
        "(function () {\nvar KEEPING\n})();\nvar OWN",
    ] {
        let code = two_controllers_with(readers);
        assert_eq!(source_readers(&code), SourceReaders::Guarded, "{code}");
    }
}

#[test]
fn a_reader_in_place_whose_variable_is_written_twice_counts_its_copies() {
    let copy = INJECTED_COPY
        .replace("FLAG", "w")
        .replace("z = false", "w = false");
    let code = called_in_place(&beside_a_joined_choice(&copy, ""));
    assert_eq!(source_readers(&code), SourceReaders::Guarded, "{code}");
    let twice = format!("{code}\nn = k;");
    assert_eq!(source_readers(&twice), SourceReaders::Unguarded, "{twice}");
    let plain = format!("{CONTROLLER_ONE_LINE}{READER}n = k;\n");
    assert_eq!(source_readers(&plain), SourceReaders::Guarded, "{plain}");
}
