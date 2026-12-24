use untwist_core::parse::parse_program;
use untwist_core::print::{print, PrintStyle};
use untwist_core::reflow::reflow_tallied;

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
