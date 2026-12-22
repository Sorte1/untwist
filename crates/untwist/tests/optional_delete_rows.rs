use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{self, node_or_skip, Mode};

fn default_lane(source: &str) -> String {
    Pipeline::new(Options {
        unpack: false,
        ..Options::default()
    })
    .run(source)
    .code()
    .to_string()
}

fn assert_same(rows: Vec<(String, String)>) {
    let Some(node) = node_or_skip() else {
        return;
    };
    let runs: [Mode<'_>; 1] = [("default", &default_lane)];
    let wrong = node_rows::mismatches(&node, &rows, &runs);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

fn reads(write: &str, read: &str) -> (String, String) {
    (
        write.to_string(),
        format!("{write};\ntry {{ console.log({read}); }} catch (e) {{ console.log(e.name); }}"),
    )
}

fn concat_reads(writes: &[&str]) -> Vec<(String, String)> {
    writes
        .iter()
        .map(|write| reads(write, "\"a\".concat(\"b\", 1)"))
        .collect()
}

const DELETES: [&str; 14] = [
    "delete String.prototype?.concat",
    "delete String.prototype?.[\"concat\"]",
    "delete (String.prototype?.concat)",
    "delete String?.prototype.concat",
    "delete String?.prototype?.concat",
    "delete (String?.prototype).concat",
    "delete (String?.prototype)?.[\"concat\"]",
    "delete globalThis?.String.prototype.concat",
    "delete globalThis.String?.prototype?.concat",
    "delete (globalThis?.String)?.prototype.concat",
    "delete \"\"?.__proto__.concat",
    "delete \"\"?.constructor?.prototype?.concat",
    "delete Object.getPrototypeOf(\"\")?.concat",
    "delete (0, String)?.prototype.concat",
];

#[test]
fn a_delete_through_an_optional_chain_patches_the_method() {
    assert_same(concat_reads(&DELETES));
}

const KEYED: [&str; 9] = [
    "delete String.prototype?.[\"con\" + \"cat\"]",
    "delete String.prototype?.[`con${\"cat\"}`]",
    "delete String.prototype?.[\"\\x63oncat\"]",
    "delete String.prototype?.[[\"con\", \"cat\"].join(\"\")]",
    "delete String.prototype?.[atob(\"Y29uY2F0\")]",
    "const kk = \"concat\"; delete String.prototype?.[kk]",
    "var k = [\"concat\"]; delete String.prototype?.[k[0]]",
    "function k() { return \"concat\"; } delete String.prototype?.[k()]",
    "for (const k of [\"concat\"]) delete String.prototype?.[k]",
];

#[test]
fn a_computed_key_of_an_optional_delete_is_read_as_the_key_it_makes() {
    assert_same(concat_reads(&KEYED));
}

const ALIASED: [&str; 8] = [
    "const p = String.prototype; delete p?.concat",
    "const { prototype } = String; delete prototype?.concat",
    "var g = globalThis; delete g?.String.prototype.concat",
    "const o = { p: String.prototype }; delete o?.p?.concat",
    "const o = { p: { q: String.prototype } }; delete (o?.p)?.q.concat",
    "function rm(o, k) { delete o?.[k]; } rm(String.prototype, \"concat\")",
    "((o) => delete o?.concat)(String.prototype)",
    "[String.prototype].forEach((p) => { delete p?.concat; })",
];

#[test]
fn an_optional_delete_through_an_alias_patches_the_method() {
    assert_same(concat_reads(&ALIASED));
}

const DEFINERS: [&str; 10] = [
    "(Object?.defineProperty)(String.prototype, \"concat\", { value: 1 })",
    "(Object?.defineProperty).call(Object, String.prototype, \"concat\", { value: 1 })",
    "(Object?.defineProperty).apply(Object, [String.prototype, \"concat\", { value: 1 }])",
    "Reflect.apply(Object?.defineProperty, Object, [String.prototype, \"concat\", { value: 1 }])",
    "(Object?.defineProperties)(String.prototype, { concat: { value: 1 } })",
    "(Object?.assign)(String.prototype, { concat: 1 })",
    "(Reflect?.set)(String.prototype, \"concat\", 1)",
    "(Reflect?.deleteProperty)(String.prototype, \"concat\")",
    "(String.prototype?.__defineGetter__)(\"concat\", () => 1)",
    "new (globalThis?.Function)(\"delete String.prototype.concat\")()",
];

#[test]
fn a_definer_named_through_an_optional_chain_patches_the_method() {
    assert_same(concat_reads(&DEFINERS));
}

const TARGETS: [&str; 5] = [
    "(String?.prototype).concat = undefined",
    "(String?.prototype).concat++",
    "[(String?.prototype).concat] = [1]",
    "for ((String?.prototype).concat of [1]);",
    "(globalThis?.String).prototype.concat = 1",
];

#[test]
fn a_write_to_a_member_of_an_optional_chain_patches_the_method() {
    assert_same(concat_reads(&TARGETS));
}

const OTHER_BUILTINS: [(&str, &str); 10] = [
    (
        "delete String.prototype?.charCodeAt",
        "\"abc\".charCodeAt(1)",
    ),
    ("delete Array.prototype?.join", "[1, 2, 3].join(\"-\")"),
    (
        "delete Array?.prototype?.reverse",
        "\"abc\".split(\"\").reverse().join(\"\")",
    ),
    (
        "delete String?.fromCharCode",
        "String.fromCharCode(72, 105)",
    ),
    (
        "const S = String; delete S?.fromCharCode",
        "String.fromCharCode(65)",
    ),
    (
        "(Object?.defineProperty)(String, \"fromCharCode\", { value: () => \"z\" })",
        "String.fromCharCode(65)",
    ),
    ("delete JSON?.parse", "JSON.parse(\"{\\\"a\\\":1}\").a"),
    ("delete Math?.pow", "Math.pow(2, 5)"),
    ("delete Math?.[\"p\" + \"ow\"]", "Math.pow(2, 5)"),
    ("delete globalThis?.atob", "atob(\"aGk=\")"),
];

#[test]
fn an_optional_delete_of_any_built_in_stops_its_fold() {
    assert_same(
        OTHER_BUILTINS
            .iter()
            .map(|(write, read)| reads(write, read))
            .collect(),
    );
}

const UNRELATED: [&str; 3] = [
    "const o = { a: 1 }; delete o?.a; console.log(o.a)",
    "delete String.prototype?.sup",
    "delete Math?.pow",
];

#[test]
fn an_unrelated_optional_delete_keeps_the_fold() {
    for write in UNRELATED {
        let code = default_lane(&format!("{write};\nconsole.log(\"a\".concat(\"b\", 1));"));
        assert!(!code.contains(".concat("), "{write}\n{code}");
    }
}
