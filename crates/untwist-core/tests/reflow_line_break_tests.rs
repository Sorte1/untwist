use untwist_core::parse::parse_program;
use untwist_core::print::{print, PrintStyle};
use untwist_core::reflow::{reflow_tallied, LineTests};

const ONE_LINE: &str = "(\"\" + function () {return 0;}).indexOf(\"\\n\") === -1";

const DECODER: &str = r#"var D = function (n) {
  if (D.done === undefined) {
    const X = function (v) {
      before();
      this.a = v;
      this.b = [1, 0, 0];
      this.c = function () {return "newState";};
      this.d = "\\w+ *\\(\\) *{\\w+ *";
      this.e = "['|\"].+['|\"];? *}";
    };
    X.prototype.m = function () {
      const r = new RegExp(this.d + this.e);
      const s = r.test(this.c.toString()) ? --this.b[1] : --this.b[0];
      return this.n(s);
    };
    X.prototype.n = function (v) {
      if (!Boolean(~v)) {
        return v;
      }
      return this.o(this.a);
    };
    X.prototype.o = function (v) {
      for (let i = 0, l = this.b[k("0x1")]; i < l; i++) {
        this.b.push(Math.round(Math.random()));
        l = this.b[k("0x1")];
      }
      return v(this.b[0]);
    };
    if (("" + function () {return 0;}).indexOf("\n") === -1) {
      new X(D).m();
    }
    D.done = true;
  }
  return n;
};
"#;

fn pretty(source: &str) -> String {
    let alloc = oxc_allocator::Allocator::default();
    let parsed = parse_program(&alloc, source);
    assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
    format!(
        "{}\n",
        print(&parsed.program, PrintStyle::Pretty).trim_end()
    )
}

fn changed(from: &str, to: &str) -> String {
    assert_eq!(DECODER.matches(from).count(), 1, "{from}");
    DECODER.replacen(from, to, 1)
}

fn joins(source: &str) -> bool {
    let out = pretty(source);
    assert_eq!(pretty(&out), out);
    assert_eq!(
        out.contains("return 0;\n"),
        !out.contains(ONE_LINE),
        "{out}"
    );
    out.contains(ONE_LINE)
}

#[test]
fn the_decoders_line_break_test_is_printed_on_one_line() {
    let out = pretty(DECODER);
    assert_eq!(out, DECODER);
    assert_eq!(reflow_tallied(out.clone()).0, out);
    assert!(joins(&changed("new X(D).m();", "new X(D)[\"m\"]();")));
    assert!(joins(&changed("return 0;", "return 0x0;")));
    assert!(joins(&changed(
        "before();",
        "guard(this, function () {})();"
    )));
}

#[test]
fn a_loop_counter_that_reuses_the_name_of_the_parameter_is_not_the_decoder() {
    assert!(joins(&changed(
        "let i = 0, l = this.b[k(\"0x1\")]; i < l; i++",
        "let v = 0, l = this.b[k(\"0x1\")]; v < l; v++"
    )));
    assert!(!joins(&changed(
        "let i = 0, l = this.b[k(\"0x1\")]; i < l; i++",
        "var v = 0, l = this.b[k(\"0x1\")]; v < l; v++"
    )));
    assert!(!joins(&changed(
        "let i = 0, l = this.b[k(\"0x1\")]; i < l; i++",
        "let i = \"\" + v, l = this.b[k(\"0x1\")]; i < l; i++"
    )));
}

#[test]
fn control_a_test_the_input_holds_across_lines_keeps_its_lines() {
    assert!(!joins(&changed("{return 0;}", "{\nreturn 0;\n}")));
}

#[test]
fn control_a_test_that_decides_anything_else_keeps_its_lines() {
    let check = "      new X(D).m();\n    }";
    let kept = [
        (
            check,
            "      new X(D).m();\n    } else {\n      other();\n    }",
        ),
        (check, "      new X(D).m();\n      other();\n    }"),
        (check, "      other();\n    }"),
        (check, "      new X(D).m(1);\n    }"),
        (check, "      new X(D, 1).m();\n    }"),
        (check, "      new Y(D).m();\n    }"),
        (check, "      t = new X(D).m();\n    }"),
        ("=== -1", "!== -1"),
        ("=== -1", "=== -1 && z"),
        ("indexOf(", "lastIndexOf("),
        ("(\"\" +", "(\"x\" +"),
    ];
    for (from, to) in kept {
        let out = pretty(&changed(from, to));
        assert!(!out.contains("function () {return 0;}"), "{to}: {out}");
    }
}

#[test]
fn control_a_checker_that_may_read_the_decoders_text_keeps_the_lines() {
    let kept = [
        ("before();", "before(v);"),
        ("before();", "text = \"\" + v;"),
        ("before();", "before(() => v);"),
        ("[1, 0, 0]", "[1, 0, 1]"),
        ("return this.o(this.a);", "return this.o(this.a) + this.a;"),
        ("return this.o(this.a);", "return this.o(\"\" + this.a);"),
        ("return this.o(this.a);", "return this.o(this.a, 1);"),
        ("return this.o(this.a);", "return this.p(this.a);"),
        ("return this.o(this.a);", "return other(this.a);"),
        ("return this.o(this.a);", "return this.o(this[k(\"0x2\")]);"),
        ("return this.o(this.a);", "return this.o(read(this));"),
        ("return v(this.b[0]);", "return v + this.b[0];"),
        ("return v(this.b[0]);", "return v(v);"),
        ("return v(this.b[0]);", "return v.toString();"),
        ("return v(this.b[0]);", "return () => v;"),
        (
            "X.prototype.o = function (v) {",
            "X.prototype.o = function (v, w) {",
        ),
        (
            "X.prototype.n = function (v) {",
            "X.prototype.o = function (v) {",
        ),
        (
            "X.prototype.n = function (v) {",
            "X.prototype[k(\"0x3\")] = function (v) {",
        ),
        ("X.prototype.n = function (v) {", "X.n = function (v) {"),
        ("    if ((", "    X.prototype = other;\n    if (("),
        ("    if ((", "    other(X);\n    if (("),
    ];
    for (from, to) in kept {
        assert!(!joins(&changed(from, to)), "{to}");
    }
}

#[test]
fn control_a_line_break_test_outside_the_decoder_keeps_its_lines() {
    let kept = [
        "if ((\"\" + function () {return 0;}).indexOf(\"\\n\") === -1) {\n  check();\n}\n",
        "var ok = (\"\" + function () {return 0;}).indexOf(\"\\n\") === -1;\n",
        "function X(v) {\n  this.a = v;\n}\nif ((\"\" + function () {return 0;}).indexOf(\"\\n\") === -1) {\n  new X(1).m();\n}\n",
    ];
    for source in kept {
        assert!(!joins(source), "{source}");
    }
}

const WORD: &str = "this.c = function () {return \"newState\";};";
const HEAD: &str = r#"this.d = "\\w+ *\\(\\) *{\\w+ *";"#;
const ENCODED_WORD: &str =
    "this.c = function () {\n const g = k;\n const h = k;\n return g(h(k(\"0x2\", \"N9\"), k(\"0x3\", \"lg\")));\n};";

const SPLIT_WORD: &str = "this.c = function () {return \"ne\" + k(\"0x2\") + \"te\";};";

fn with_values(word: &str, head: &str) -> String {
    let source = changed(WORD, word);
    assert_eq!(source.matches(HEAD).count(), 1);
    source.replacen(HEAD, head, 1)
}

#[test]
fn a_checker_whose_texts_are_still_encoded_is_the_decoders() {
    let encoded = [
        "this.d = f(g(k(\"0x4\", \"UL\"), k(\"0x5\", \"mx\")));",
        "this.d = k(1299, \"2r\") + \"w+\" + k(\"0x5\");",
    ];
    for head in encoded {
        assert!(joins(&with_values(ENCODED_WORD, head)), "{head}");
        assert!(joins(&with_values(SPLIT_WORD, head)), "{head}");
        assert!(joins(&with_values(WORD, head)), "{head}");
    }
}

#[test]
fn control_a_checker_with_another_constant_regex_keeps_the_lines() {
    let tail = r#"this.e = "['|\"].+['|\"];? *}";"#;
    let other_heads = [
        "this.d = \"another text\";",
        "this.d = \"another \" + \"text\";",
        "this.d = \"function\\\\(\\\\)\\\\{return'\";",
        "this.d = \"\";",
    ];
    for head in other_heads {
        assert!(!joins(&with_values(WORD, head)), "{head}");
        assert!(!joins(&with_values(ENCODED_WORD, head)), "{head}");
    }
    assert!(!joins(&changed(tail, "this.e = \"newState';\\\\}\";")));
    assert!(joins(&with_values(
        WORD,
        r#"this.d = "\\w+ *\\(\\) " + "*{\\w+ *";"#
    )));
}

#[test]
fn the_encoded_function_whose_text_is_checked_keeps_the_lines_of_the_input() {
    let split = with_values(SPLIT_WORD, HEAD);
    assert!(pretty(&split).contains(SPLIT_WORD));
    let across = split.replace(SPLIT_WORD, &SPLIT_WORD.replace("{return", "{\nreturn"));
    assert!(joins(&across));
    assert!(!pretty(&across).contains(SPLIT_WORD));
}

#[test]
fn control_a_checker_with_any_other_value_keeps_the_lines() {
    let refused = [
        "this.d = function () {return \"x\";};",
        "this.d = () => \"x\";",
        "this.d = k(function () {return \"x\";});",
        "this.d = z = \"x\";",
        "this.d = k(z = \"x\");",
        "this.d = this.c;",
        "this.d = k(this);",
        "this.d = k(v);",
        "this.d = \"\" + v;",
        "this.d = v(\"0x1\");",
        "this.d = k(D);",
        "this.d = \"\" + D;",
        "this.d = D(\"0x1\");",
        "this.d = k(z);",
        "this.d = z;",
        "this.d = z.k(\"0x1\");",
        "this.d = new k(\"0x1\");",
        "this.d = k(...\"0x1\");",
        "this.d = k?.(\"0x1\");",
        "this.d = eval(\"0x1\");",
        "this.d = \"x\" - \"y\";",
        "this.d = `${z}`;",
        "this.d = 1;",
    ];
    for head in refused {
        assert!(!joins(&with_values(WORD, head)), "{head}");
    }
    let refused = [
        "this.c = \"newState\";",
        "this.c = () => {return \"newState\";};",
        "this.c = function (w) {return \"newState\";};",
        "this.c = function () {return \"\" + D;};",
        "this.c = function () {return k(v);};",
        "this.c = function () {const g = D;return g(\"0x1\");};",
        "this.c = function () {const g = eval;return g(\"0x1\");};",
        "this.c = function () {const g = k(\"0x1\");return g(\"0x1\");};",
        "this.c = function () {other();return \"newState\";};",
    ];
    for word in refused {
        assert!(!joins(&with_values(word, HEAD)), "{word}");
    }
}

#[test]
fn control_a_checker_without_the_regex_step_keeps_the_lines() {
    let kept = [
        ("new RegExp(this.d + this.e)", "new RegExp(this.e + this.d)"),
        ("new RegExp(this.d + this.e)", "new RegExp(this.d)"),
        ("new RegExp(this.d + this.e)", "other(this.d + this.e)"),
        ("r.test(this.c.toString())", "r.test(this.e.toString())"),
        ("r.test(this.c.toString())", "q.test(this.c.toString())"),
        ("r.test(this.c.toString())", "r.exec(this.c.toString())"),
        ("r.test(this.c.toString())", "r.test(\"\" + this.c)"),
        ("? --this.b[1] :", "? --this.b[0] :"),
        ("return this.n(s);", "return this.n(r);"),
        ("return this.n(s);", "return s;"),
        (
            "X.prototype.o = function",
            "X.prototype.m = function () {\n      other();\n    };\n    X.prototype.o = function",
        ),
        ("return this.n(s);", "other();\n      return this.n(s);"),
    ];
    for (from, to) in kept {
        assert!(!joins(&changed(from, to)), "{to}");
    }
}

#[test]
fn control_a_printed_text_that_no_longer_matches_the_program_is_left_alone() {
    let alloc = oxc_allocator::Allocator::default();
    let parsed = parse_program(&alloc, DECODER);
    let across = DECODER.replace("{return 0;}", "{\n      return 0;\n    }");
    let tests = LineTests::of(&parsed.program, &across);
    assert_eq!(tests.join(across.clone()), DECODER);
    let doubled = format!("{across}{}", across.replacen("var D", "D", 1));
    let unreadable = format!("{across}(");
    for code in [doubled, unreadable, String::new()] {
        assert_eq!(tests.join(code.clone()), code);
    }
}
