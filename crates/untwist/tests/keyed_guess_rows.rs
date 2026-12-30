use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{mismatches, node_or_skip, Mode};

const DECODER: &str = r#"function obfK() { const b = ["TXMeq", "next", "log", "sum", "osGin", "valueOf", "__defineGetter__", "me"]; obfK = function () { return b; }; return obfK(); } function obfN(e, f) { const h = obfK(); let i = h[e]; return i; }"#;
const TABLE: &str = r#"function obfL(c) { const d = { IeVHU: function (g, h) { return g(h); } }, e = obfN, f = { TXMeq: function (g, h) { return g * h; }, osGin: function (g, h) { return g <= h; } }; if (f.osGin(c, 1)) { return 1; } else { return f[obfN(0)](c, obfL(c - 1)); } }"#;
const CONTROLLER: &str = r#"function obfO(d) { const e = { MtpzX: "wjTEc", oYuzp: "xTzDN", yrOYs: function (j, k) { return j(k); } }, f = obfN, g = obfN, h = { wjTEc: e.yrOYs(g, 1) }; var i = d; return { next: function () { return h[e.MtpzX] === h.wjTEc ? (i += 1, i) : LwOqhq[e.MtpzX](d, LwOqhq[e.oYuzp](e, f)); } }; } const obfU = obfO(4);"#;
const PRINT: &str = "console[obfN(2)](obfN(3), obfL(5), obfL(3), obfU[obfN(1)]());";
const LIVE_READ: &str = "return f[obfN(0)](c, obfL(c - 1));";
const TABLE_KEY: &str = "TXMeq:";
const OTHER_KEY: &str = "pQrsT";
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

const KEPT: [(&str, &str); 13] = [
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
    (
        "handed-out-by-value-of-under-an-encoded-key",
        "f[obfN(5)]().TXMeq = function (g, h) { return g + h; }; return f[obfN(0)](c, obfL(c - 1));",
    ),
    (
        "given-a-getter-under-an-encoded-key",
        "f[obfN(6)](\"TXMeq\", function () { return function (g, h) { return g + h; }; }); return f[obfN(0)](c, obfL(c - 1));",
    ),
    (
        "handed-out-by-a-method-the-program-adds",
        "Object.prototype.me = function () { return this; }; f[obfN(7)]().TXMeq = function (g, h) { return g + h; }; return f[obfN(0)](c, obfL(c - 1));",
    ),
    (
        "handed-out-by-a-method-added-under-an-encoded-key",
        "Object.prototype[obfN(7)] = function () { return this; }; f[obfN(7)]().TXMeq = function (g, h) { return g + h; }; return f[obfN(0)](c, obfL(c - 1));",
    ),
];

const REFUTED_BY_ANOTHER_OBJECT: [(&str, &str); 2] = [
    (
        "another-object-written-in-a-branch-that-runs",
        r#"function obfE(D) { const q = { pQrsT: function (J, U) { return J + U; }, bgWrN: "hAtQe" }; if (D.length > 3) { q.pQrsT = function (J, U) { return U + J; }; } console.log(q.pQrsT("hi ", D), q.bgWrN); } obfE("ada"); obfE("grace");"#,
    ),
    (
        "another-object-listed-in-a-branch-that-runs",
        r#"function obfE(D) { const q = { pQrsT: function (J, U) { return J + U; }, bgWrN: "hAtQe" }; if (D.length > 3) { console.log(Object.keys(q).join()); } console.log(q.pQrsT("hi ", D), q.bgWrN); } obfE("ada"); obfE("grace");"#,
    ),
];

const OTHER_ARRAY_NAME: &str = "obfX";
const OTHER_ARRAY: &str = r#"function obfX() { const b = ["left", "right", "up", "down"]; obfX = function () { return b; }; return obfX(); }"#;
const BESIDE_ANOTHER_DECODER: [(&str, &str); 3] = [
    (
        "the-other-array-is-reversed",
        "function obfY(e, f) { const h = obfX(); let i = h[e]; return i; } obfX().reverse(); console.log(obfY(0), obfY(1));",
    ),
    (
        "the-other-decoder-counts-its-calls",
        "let n = 0; function obfY(e, f) { n++; const h = obfX(); let i = h[(e + n) % 4]; return i; } console.log(obfY(0), obfY(1));",
    ),
    (
        "the-other-decoder-reads-its-host",
        "function obfY(e, f) { const h = obfX(); let i = h[(e + process.argv.length) % 4]; return i; } console.log(obfY(0), obfY(1));",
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

fn beside(used: &str) -> String {
    format!("{}\n{used}", program(LIVE_READ))
}

fn beside_another_decoder(used: &str) -> String {
    beside(&format!("{OTHER_ARRAY} {used}"))
}

#[test]
fn a_retry_that_decodes_everything_is_refused_while_another_guess_is_wrong() {
    let lost: Vec<_> = REFUTED_BY_ANOTHER_OBJECT
        .iter()
        .map(|(label, used)| (label, code(&beside(used), true)))
        .filter(|(_, code)| !code.contains(OTHER_KEY) || !code.contains(ENCODED))
        .collect();
    assert!(lost.is_empty(), "{lost:?}");
}

#[test]
fn a_decoder_that_cannot_be_decoded_does_not_keep_the_other_one() {
    let wrong: Vec<_> = BESIDE_ANOTHER_DECODER
        .iter()
        .map(|(label, used)| (label, code(&beside_another_decoder(used), true)))
        .filter(|(_, code)| code.contains(ENCODED) || !code.contains(OTHER_ARRAY_NAME))
        .collect();
    assert!(wrong.is_empty(), "{wrong:?}");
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
        .chain(
            REFUTED_BY_ANOTHER_OBJECT
                .iter()
                .map(|(label, used)| (label.to_string(), beside(used))),
        )
        .chain(
            BESIDE_ANOTHER_DECODER
                .iter()
                .map(|(label, used)| (label.to_string(), beside_another_decoder(used))),
        )
        .collect();
    let default_lane = |source: &str| code(source, false);
    let unsafe_lane = |source: &str| code(source, true);
    let modes: [Mode<'_>; 2] = [("default", &default_lane), ("unsafe", &unsafe_lane)];
    let wrong = mismatches(&node, &rows, &modes);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
