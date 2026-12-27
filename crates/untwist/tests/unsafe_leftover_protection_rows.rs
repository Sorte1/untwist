use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{self, node_or_skip, Mode};

const CONSOLE_PROTECTION: &str = r#"var c = function () {
  var x = true;
  return function (G, j) {
    var g = x ? function () {if (j) {var Z = j.apply(G, arguments);j = null;return Z;}} : function () {};
    x = false;
    return g;
  };
}();
var s = c(this, function () {
  const w = typeof window !== "undefined" ? window : typeof process === "object" && typeof require === "function" && typeof global === "object" ? global : this;
  const A = w.console = w.console || {};
  const q = ["log", "warn", "info", "error", "exception", "table", "trace"];
  for (let O = 0; O < q.length; O++) {
    const m = c.constructor.prototype.bind(c);
    const U = q[O];
    const H = A[U] || m;
    m.__proto__ = c.bind(c);
    m.toString = H.toString.bind(H);
    A[U] = m;
  }
});
s();
console.log("test");
"#;

type Edits = &'static [(&'static str, &'static str)];

const WRAPPED: [(&str, Edits); 9] = [
    ("as-emitted", &[]),
    (
        "loop-body",
        &[
            ("    const m =", "    {const m ="),
            ("A[U] = m;", "A[U] = m;}"),
        ],
    ),
    (
        "loop-body-with-a-bare-var",
        &[
            ("    const m =", "    var k;{const m ="),
            ("A[U] = m;", "A[U] = m;}"),
        ],
    ),
    (
        "controller-body-after-a-bare-var",
        &[
            ("  var x = true;", "  var k;{var x = true;"),
            ("  };\n}();", "  };}\n}();"),
        ],
    ),
    (
        "returned-function-after-a-bare-var",
        &[
            ("    var g = x", "    var i;{var g = x"),
            ("return g;", "return g;}"),
        ],
    ),
    (
        "guarded-function-after-a-bare-var",
        &[
            ("{if (j) {", "{var o;{if (j) {"),
            ("return Z;}}", "return Z;}}}"),
        ],
    ),
    (
        "guarded-branch",
        &[("{var Z = j", "{{var Z = j"), ("return Z;}", "return Z;}}")],
    ),
    (
        "guarded-branch-after-a-bare-var",
        &[
            ("{var Z = j", "{var o;{{var Z = j"),
            ("return Z;}", "return Z;}}}"),
        ],
    ),
    (
        "callback-body-after-a-bare-var",
        &[
            ("  const w =", "  var k;{const w ="),
            ("  }\n});", "  }}\n});"),
        ],
    ),
];

const CHANGED: [(&str, Edits); 8] = [
    (
        "loop-block-runs-more",
        &[
            (
                "    const m =",
                "    {process.stdout.write(\".\");const m =",
            ),
            ("A[U] = m;", "A[U] = m;}"),
        ],
    ),
    (
        "loop-block-declares-its-own-list",
        &[
            ("    const m =", "    {let q = [\"warn\"];const m ="),
            ("A[U] = m;", "A[U] = m;}"),
        ],
    ),
    (
        "loop-block-has-a-neighbour",
        &[
            ("    const m =", "    A.count = 1;{const m ="),
            ("A[U] = m;", "A[U] = m;}"),
        ],
    ),
    (
        "loop-block-declares-a-function",
        &[
            ("    const m =", "    {function U1() { return q; }const m ="),
            ("A[U] = m;", "A[U] = m;U1();}"),
        ],
    ),
    (
        "returned-function-after-an-initialised-var",
        &[
            (
                "    var g = x",
                "    var i = process.stdout.write(\"!\");{var g = x",
            ),
            ("return g;", "return g;}"),
        ],
    ),
    (
        "guarded-function-with-its-own-callee",
        &[
            ("{if (j) {", "{let j;{if (j) {"),
            ("return Z;}}", "return Z;}}}"),
        ],
    ),
    (
        "controller-block-with-its-own-flag",
        &[
            (
                "  return function (G, j) {",
                "  {let x = false;return function (G, j) {",
            ),
            ("  };\n}();", "  };}\n}();"),
        ],
    ),
    (
        "guarded-branch-with-its-own-callee",
        &[
            (
                "{var Z = j",
                "{let j = {apply: function () { process.stdout.write(\"own\"); }};{var Z = j",
            ),
            ("return Z;}", "return Z;}}"),
        ],
    ),
];

fn program(edits: Edits) -> String {
    edits
        .iter()
        .fold(CONSOLE_PROTECTION.to_string(), |text, (from, to)| {
            assert_eq!(text.matches(from).count(), 1, "{from}");
            text.replacen(from, to, 1)
        })
}

fn lane(source: &str, unsafe_transforms: bool) -> String {
    Pipeline::new(Options {
        unsafe_transforms,
        ..Options::default()
    })
    .run(source)
    .code()
    .to_string()
}

fn wrong_rows(programs: &[(&str, Edits)], modes: &[Mode<'_>]) -> Vec<String> {
    let Some(node) = node_or_skip() else {
        return Vec::new();
    };
    let rows: Vec<_> = programs
        .iter()
        .map(|(label, edits)| (label.to_string(), program(edits)))
        .collect();
    node_rows::mismatches(&node, &rows, modes)
}

#[test]
fn a_console_protection_wrapped_in_plain_blocks_is_removed() {
    let left: Vec<_> = WRAPPED
        .iter()
        .map(|(label, edits)| (label, lane(&program(edits), true)))
        .filter(|(_, code)| code.trim() != "console.log(\"test\");")
        .collect();
    assert!(left.is_empty(), "{left:#?}");
}

#[test]
fn a_block_that_changes_the_protection_keeps_it() {
    let removed: Vec<_> = CHANGED
        .iter()
        .map(|(label, edits)| (label, lane(&program(edits), true)))
        .filter(|(_, code)| !code.contains(".apply("))
        .collect();
    assert!(removed.is_empty(), "{removed:#?}");
}

#[test]
fn a_protection_kept_in_a_lane_prints_what_the_program_prints() {
    let default_lane = |source: &str| lane(source, false);
    let unsafe_lane = |source: &str| lane(source, true);
    let mut wrong = wrong_rows(&WRAPPED[1..], &[("default", &default_lane)]);
    wrong.extend(wrong_rows(
        &CHANGED,
        &[("default", &default_lane), ("unsafe", &unsafe_lane)],
    ));
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
