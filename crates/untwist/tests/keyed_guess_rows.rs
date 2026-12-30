use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{mismatches, node_or_skip, Mode};

const DECODER: &str = r#"function obfK() { const b = ["TXMeq", "next", "log", "sum", "osGin"]; obfK = function () { return b; }; return obfK(); } function obfN(e, f) { const h = obfK(); let i = h[e]; return i; }"#;
const TABLE: &str = r#"function obfL(c) { const d = { IeVHU: function (g, h) { return g(h); } }, e = obfN, f = { TXMeq: function (g, h) { return g * h; }, osGin: function (g, h) { return g <= h; } }; if (f.osGin(c, 1)) { return 1; } else { return f[obfN(0)](c, obfL(c - 1)); } }"#;
const CONTROLLER: &str = r#"function obfO(d) { const e = { MtpzX: "wjTEc", oYuzp: "xTzDN", yrOYs: function (j, k) { return j(k); } }, f = obfN, g = obfN, h = { wjTEc: e.yrOYs(g, 1) }; var i = d; return { next: function () { return h[e.MtpzX] === h.wjTEc ? (i += 1, i) : LwOqhq[e.MtpzX](d, LwOqhq[e.oYuzp](e, f)); } }; } const obfU = obfO(4);"#;
const PRINT: &str = "console[obfN(2)](obfN(3), obfL(5), obfL(3), obfU[obfN(1)]());";
const LIVE_READ: &str = "return f[obfN(0)](c, obfL(c - 1));";
const TABLE_KEY: &str = "TXMeq:";
const ENCODED: &str = "obfK";

const SOLVED: [(&str, &str); 5] = [
    ("read-under-an-encoded-key", LIVE_READ),
    (
        "read-under-a-forwarded-key",
        "return f[d.IeVHU(e, 0)](c, obfL(c - 1));",
    ),
    (
        "two-reads-under-encoded-keys",
        "return f[obfN(4)](c, 1) ? 1 : f[obfN(0)](c, obfL(c - 1));",
    ),
    (
        "read-in-a-nested-function",
        "return (function (m) { return f[obfN(0)](m, obfL(m - 1)); })(c);",
    ),
    (
        "read-beside-a-named-read",
        "return f[obfN(0)](c, f.TXMeq(1, obfL(c - 1)));",
    ),
];

const KEPT: [(&str, &str); 9] = [
    (
        "handed-out-whole-in-a-branch-that-runs",
        "console.log(Object.keys(f).length); return f[obfN(0)](c, obfL(c - 1));",
    ),
    (
        "written-under-an-encoded-key",
        "f[obfN(0)] = function (g, h) { return g + h; }; return f[obfN(0)](c, obfL(c - 1));",
    ),
    (
        "written-by-name-in-a-branch-that-runs",
        "f.TXMeq = function (g, h) { return g + h; }; return f[obfN(0)](c, obfL(c - 1));",
    ),
    (
        "deleted-under-an-encoded-key",
        "delete f[obfN(4)]; return f[obfN(0)](c, obfL(c - 1)) + Object.keys(f).length;",
    ),
    (
        "changed-through-an-alias",
        "const u = f; u[obfN(0)] = function (g, h) { return g + h; }; return f[obfN(0)](c, obfL(c - 1));",
    ),
    (
        "read-under-a-key-the-input-decides",
        "return typeof f[c > 3 ? \"TXMeq\" : \"none\"] + f[obfN(0)](1, 2) + obfL(c - 1);",
    ),
    (
        "read-under-a-key-that-is-missing",
        "return typeof f[obfN(1)] + f[obfN(0)](1, 2) + obfL(c - 1) + Object.keys(f);",
    ),
    (
        "read-as-a-value",
        "const u = f[obfN(0)]; return u.length + u.name + Object.keys(f) + obfL(c - 1);",
    ),
    (
        "listed-by-a-loop",
        "let u = 0; for (const k in f) { u += f[k](2, 3); } return u + f[obfN(0)](c, obfL(c - 1));",
    ),
];

fn code(source: &str, unsafe_transforms: bool) -> String {
    Pipeline::new(Options {
        unsafe_transforms,
        ..Options::default()
    })
    .run(source)
    .code()
    .to_string()
}

fn program(used: &str) -> String {
    let table = TABLE.replace(LIVE_READ, used);
    assert!(table.contains(used));
    format!("{DECODER}\n{table}\n{CONTROLLER}\n{PRINT}")
}

#[test]
fn the_unsafe_lane_decodes_beside_a_read_whose_key_is_still_encoded() {
    let left: Vec<_> = SOLVED
        .iter()
        .map(|(label, used)| (label, code(&program(used), true)))
        .filter(|(_, code)| code.contains(ENCODED) || code.contains(TABLE_KEY))
        .collect();
    assert!(left.is_empty(), "{left:?}");
}

#[test]
fn the_unsafe_lane_keeps_an_object_that_is_used_whole_beside_an_encoded_key() {
    let lost: Vec<_> = KEPT
        .iter()
        .map(|(label, used)| (label, code(&program(used), true)))
        .filter(|(_, code)| !code.contains(TABLE_KEY))
        .collect();
    assert!(lost.is_empty(), "{lost:?}");
}

#[test]
fn waiting_for_an_encoded_key_keeps_what_the_program_prints() {
    let Some(node) = node_or_skip() else {
        return;
    };
    let rows: Vec<_> = SOLVED
        .iter()
        .chain(&KEPT)
        .map(|(label, used)| (label.to_string(), program(used)))
        .collect();
    let default_lane = |source: &str| code(source, false);
    let unsafe_lane = |source: &str| code(source, true);
    let modes: [Mode<'_>; 2] = [("default", &default_lane), ("unsafe", &unsafe_lane)];
    let wrong = mismatches(&node, &rows, &modes);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
