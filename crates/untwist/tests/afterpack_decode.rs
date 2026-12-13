use untwist::{Options, Pipeline};
use untwist_testing::js_files_in;
use untwist_testing::node_rows::{self, node_or_skip, Mode};

const UNSAFE_CLEAN: [&str; 8] = [
    "strings",
    "greeting",
    "functions",
    "objects",
    "classes",
    "control",
    "mixed",
    "numbers",
];
const DEFAULT_CLEAN: [&str; 5] = ["greeting", "functions", "objects", "numbers", "control"];
const ENVELOPE: [&str; 3] = ["({} + \"\")", "% 95", "})(globalThis)"];

fn lane(source: &str, unsafe_transforms: bool) -> String {
    Pipeline::new(Options {
        unsafe_transforms,
        ..Options::default()
    })
    .run(source)
    .code()
    .to_string()
}

fn default_lane(source: &str) -> String {
    lane(source, false)
}

fn unsafe_lane(source: &str) -> String {
    lane(source, true)
}

fn fixtures() -> Vec<(String, String)> {
    let fixtures = js_files_in("fixtures/afterpack");
    assert_eq!(fixtures.len(), 32);
    fixtures
}

fn preset(name: &str) -> Vec<(String, String)> {
    fixtures()
        .into_iter()
        .filter(|(label, _)| {
            label
                .rsplit('/')
                .next()
                .is_some_and(|file| file.starts_with(&format!("{name}--")))
        })
        .collect()
}

fn light(program: &str) -> String {
    preset("light")
        .into_iter()
        .find(|(label, _)| label.ends_with(&format!("light--{program}-1.js")))
        .map(|(_, source)| source)
        .unwrap_or_else(|| panic!("no light fixture for {program}"))
}

fn envelope_left(code: &str) -> Vec<&'static str> {
    ENVELOPE
        .iter()
        .copied()
        .filter(|mark| code.contains(mark))
        .collect()
}

fn replaced(source: &str, from: &str, to: &str) -> String {
    assert!(source.contains(from), "{from} not in the fixture");
    source.replacen(from, to, 1)
}

#[test]
fn every_afterpack_fixture_prints_what_node_prints_in_both_lanes() {
    let Some(node) = node_or_skip() else {
        return;
    };
    let runs: [Mode<'_>; 2] = [("default", &default_lane), ("unsafe", &unsafe_lane)];
    let wrong = node_rows::mismatches(&node, &fixtures(), &runs);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn light_strings_decode_and_the_envelope_goes_under_unsafe() {
    for program in UNSAFE_CLEAN {
        let code = unsafe_lane(&light(program));
        assert!(envelope_left(&code).is_empty(), "{program}\n{code}");
    }
}

#[test]
fn light_strings_decode_and_the_envelope_goes_in_the_default_lane_when_no_built_in_is_aliased() {
    for program in DEFAULT_CLEAN {
        let code = default_lane(&light(program));
        assert!(envelope_left(&code).is_empty(), "{program}\n{code}");
    }
    let code = default_lane(&light("greeting"));
    assert!(code.contains("\"hello, \""), "{code}");
}

#[test]
fn a_program_that_passes_built_ins_around_keeps_its_envelope_in_the_default_lane() {
    let code = default_lane(&light("classes"));
    assert!(code.contains("% 95"), "{code}");
}

#[test]
fn the_sorting_non_ascii_decoders_decode_under_unsafe() {
    let code = unsafe_lane(&light("strings"));
    assert!(code.contains("caf\u{e9} na\u{ef}ve fa\u{e7}ade"), "{code}");
}

#[test]
fn a_body_that_patches_split_keeps_the_decoder_in_the_default_lane() {
    let source = replaced(
        &light("greeting"),
        "greet=function(S)",
        "String.prototype.split=function(){return[\"h\",\"i\"]};greet=function(S)",
    );
    let code = default_lane(&source);
    assert!(code.contains("% 95"), "{code}");
    let Some(node) = node_or_skip() else {
        return;
    };
    let runs: [Mode<'_>; 1] = [("default", &default_lane)];
    let rows = [("patched-split.js".to_string(), source)];
    let wrong = node_rows::mismatches(&node, &rows, &runs);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_shadowing_global_this_keeps_the_global_parameter() {
    let source = replaced(
        &light("greeting"),
        "Q[O][N](greet(guests[i]));",
        "(globalThis=>Q[O][N](greet(guests[i])))(0);",
    );
    let code = unsafe_lane(&source);
    assert!(code.contains("})(globalThis)"), "{code}");
    assert!(!code.contains("% 95"), "{code}");
    let Some(node) = node_or_skip() else {
        return;
    };
    let runs: [Mode<'_>; 2] = [("default", &default_lane), ("unsafe", &unsafe_lane)];
    let rows = [("shadowed-global.js".to_string(), source)];
    let wrong = node_rows::mismatches(&node, &rows, &runs);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn an_early_statement_keeps_the_envelope() {
    let source = format!(
        "String.prototype.split = function () {{ return [\"h\", \"i\"]; }};\n{}",
        light("greeting")
    );
    for code in [default_lane(&source), unsafe_lane(&source)] {
        assert!(code.contains("% 95"), "{code}");
    }
}

#[test]
fn a_decoder_that_keeps_state_in_an_outer_argument_is_kept() {
    let source = "var a;((P)=>{((D)=>{((G)=>{G.console.log(D(\"x\")+D(\"y\"))})(globalThis)})((s)=>(P.push(s),P.join(\"\")))})([]);";
    for code in [default_lane(source), unsafe_lane(source)] {
        assert!(code.contains("push"), "{code}");
    }
}

#[test]
fn a_decoder_that_writes_an_outer_parameter_is_kept() {
    let source = "var a;((P)=>{((D)=>{((G)=>{G.console.log(D(\"x\")+D(\"y\"))})(globalThis)})((s)=>(P+=1,s+P))})(0);";
    for code in [default_lane(source), unsafe_lane(source)] {
        assert!(code.contains("+= 1"), "{code}");
    }
}

#[test]
fn a_deleted_global_parameter_is_not_written_as_global_this() {
    let source = replaced(
        &light("greeting"),
        "greet=function(S)",
        "Q[O][N](delete Q);greet=function(S)",
    );
    let code = unsafe_lane(&source);
    assert!(!code.contains("delete globalThis"), "{code}");
    let Some(node) = node_or_skip() else {
        return;
    };
    let runs: [Mode<'_>; 1] = [("unsafe", &unsafe_lane)];
    let rows = [("deleted-global.js".to_string(), source)];
    let wrong = node_rows::mismatches(&node, &rows, &runs);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_program_that_replaces_the_helper_built_in_keeps_its_envelope_in_the_default_lane() {
    let source = replaced(
        &light("control"),
        "classify=function(O)",
        "Reflect.construct=function(c,a){return new c(\"patched\")};classify=function(O)",
    );
    let code = default_lane(&source);
    assert!(code.contains("% 95"), "{code}");
    let Some(node) = node_or_skip() else {
        return;
    };
    let runs: [Mode<'_>; 1] = [("default", &default_lane)];
    let rows = [("patched-construct.js".to_string(), source)];
    let wrong = node_rows::mismatches(&node, &rows, &runs);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

fn light_envelope(body: &str, decoder: &str) -> String {
    format!("((P)=>{{((G8)=>{{((Q)=>{{{body}}})(globalThis)}})({decoder})}})(\"\"[\"constructor\"][\"fromCharCode\"]);")
}

fn node_equal_in_both(label: &str, source: &str) {
    let Some(node) = node_or_skip() else {
        return;
    };
    let runs: [Mode<'_>; 2] = [("default", &default_lane), ("unsafe", &unsafe_lane)];
    let rows = [(label.to_string(), source.to_string())];
    let wrong = node_rows::mismatches(&node, &rows, &runs);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_sort_whose_elements_convert_themselves_is_not_decoded() {
    let value_of = light_envelope(
        "Q.console.log(G8(\"x\"));",
        "An=>{let n=0;const mk=v=>{const x=[v];x.valueOf=()=>(n++,v);return x;};\
         [mk(3),mk(1),mk(2)].sort((a,b)=>a-b+0*a.length);return \"n=\"+n;}",
    );
    let to_string = light_envelope(
        "Q.console.log(G8(\"x\"));",
        "An=>{let n=0;const mk=v=>{const x=[v];x.toString=()=>(n++,\"\"+v);return x;};\
         [mk(3),mk(1),mk(2)].sort((a,b)=>(a>b)-(a<b)+0*a.length);return \"n=\"+n;}",
    );
    for source in [&value_of, &to_string] {
        for code in [default_lane(source), unsafe_lane(source)] {
            assert!(code.contains("sort"), "{code}");
        }
    }
    node_equal_in_both("sort-value-of.js", &value_of);
    node_equal_in_both("sort-to-string.js", &to_string);
}

#[test]
fn a_decoder_reading_function_source_text_is_not_decoded() {
    let source = light_envelope(
        "Q.console.log(G8(\"len=\"));",
        "An=>An+(function(a){return a}+\"\").length",
    );
    for code in [default_lane(&source), unsafe_lane(&source)] {
        assert!(code.contains("G8(\"len=\")"), "{code}");
    }
}

#[test]
fn a_body_that_deletes_or_replaces_global_this_keeps_the_global_parameter() {
    let decoder = "An=>An.split(\"\").map(c=>P(c.charCodeAt(0)+1)).join(\"\")";
    let bodies = [
        ("delete-global-this.js", "delete globalThis;Q.console.log(G8(\"gdkkn\"));"),
        (
            "replace-global-this.js",
            "Q.globalThis={console:{log(){Q.console.log(\"hijacked\");}}};Q.console.log(G8(\"gdkkn\"));",
        ),
        (
            "replace-computed.js",
            "const k=\"global\"+\"This\";Q[k]={console:{log(){}}};Q.console.log(G8(\"gdkkn\"));",
        ),
    ];
    for (label, body) in bodies {
        let source = light_envelope(body, decoder);
        let code = unsafe_lane(&source);
        assert!(code.contains("\"hello\""), "{code}");
        assert!(!code.contains("globalThis.console"), "{code}");
        node_equal_in_both(label, &source);
    }
}

const GATED: &str = r#"((P) => {
  true ? (false ? 1 : ((G8) => {
    ((Q) => {
      Q.console.log(G8("gdkkn"));
    })(globalThis);
  }))(true ? ((An) => An.split("").map((c) => P(c.charCodeAt(0) + 1)).join("")) : 0) : 0;
})(""["constructor"]["fromCharCode"]);
"#;

#[test]
fn an_envelope_behind_literal_conditionals_decodes_under_unsafe() {
    let code = unsafe_lane(GATED);
    assert!(code.contains("\"hello\""), "{code}");
    assert!(!code.contains("G8"), "{code}");
    let Some(node) = node_or_skip() else {
        return;
    };
    let runs: [Mode<'_>; 2] = [("default", &default_lane), ("unsafe", &unsafe_lane)];
    let rows = [("gated-envelope.js".to_string(), GATED.to_string())];
    let wrong = node_rows::mismatches(&node, &rows, &runs);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn an_envelope_behind_a_runtime_test_is_kept() {
    let source = GATED.replacen("true ? (false", "globalThis.go ? (false", 1);
    let code = unsafe_lane(&source);
    assert!(code.contains("G8"), "{code}");
    for (from, to) in [
        ("true ? ((An)", "globalThis.go ? ((An)"),
        ("false ? 1 :", "globalThis.go ? 1 :"),
    ] {
        let code = unsafe_lane(&GATED.replacen(from, to, 1));
        assert!(code.contains("G8"), "{code}");
    }
}

#[test]
fn every_medium_hard_and_extreme_fixture_loses_its_envelope_under_unsafe() {
    for name in ["medium", "hard", "extreme"] {
        for (label, source) in preset(name) {
            let left = envelope_left(&unsafe_lane(&source));
            assert!(left.is_empty(), "{label} keeps {left:?}");
        }
    }
}

const GLOBAL_WRITE: &str = r#"((P) => {
  ((G8) => {
    ((Q) => {
      WRITE;
      Q.console.log(G8("gdkkn"), Q.note);
    })(globalThis);
  })((An) => An.split("").map((c) => P(c.charCodeAt(0) + 1)).join(""));
})(""["constructor"]["fromCharCode"]);
"#;

fn global_write(write: &str) -> String {
    GLOBAL_WRITE.replacen("WRITE", write, 1)
}

#[test]
fn a_global_write_under_a_plain_key_decodes_in_the_default_lane() {
    let source = global_write("Q.note = 1");
    let code = default_lane(&source);
    assert!(code.contains("\"hello\""), "{code}");
    let Some(node) = node_or_skip() else {
        return;
    };
    let runs: [Mode<'_>; 1] = [("default", &default_lane)];
    let rows = [("plain-global-write.js".to_string(), source)];
    let wrong = node_rows::mismatches(&node, &rows, &runs);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_global_write_under_a_built_in_or_unknown_key_keeps_the_envelope_in_the_default_lane() {
    for write in [
        "Q.String = Q.String",
        "Q[Q.note] = 1",
        "Q.__proto__ = Q.__proto__",
        "Q.self = Q",
    ] {
        let code = default_lane(&global_write(write));
        assert!(code.contains("G8"), "{write}: {code}");
    }
}

const DEFAULT_CLEAN_KEYED: [(&str, &[&str]); 3] = [
    ("medium", &["greeting", "functions", "objects", "numbers"]),
    ("hard", &["greeting", "functions", "objects"]),
    ("extreme", &["greeting", "functions", "numbers"]),
];

#[test]
fn keyed_fixtures_lose_their_envelope_and_loop_helpers_in_the_default_lane() {
    for (name, programs) in DEFAULT_CLEAN_KEYED {
        for (label, source) in preset(name) {
            let clean = programs
                .iter()
                .any(|program| label.ends_with(&format!("{name}--{program}-1.js")));
            if !clean {
                continue;
            }
            let code = default_lane(&source);
            let left = envelope_left(&code);
            assert!(left.is_empty(), "{label} keeps {left:?}");
            assert!(!code.contains("while (typeof"), "{label}: {code}");
        }
    }
}

#[test]
fn a_global_write_under_a_known_constant_key_writes_global_this_under_unsafe() {
    let decoder = "An=>An.split(\"\").map(c=>P(c.charCodeAt(0)+1)).join(\"\")";
    let bodies = [
        ("constant-key.js", "const k=\"note\";Q[k]=1;Q.console.log(G8(\"gdkkn\"),Q.note);"),
        ("decoded-key.js", "const k=G8(\"mnsd\");Q[k]=2;Q.console.log(G8(\"gdkkn\"),Q.note);"),
        (
            "typeof-and-strict-this.js",
            "class C{set(k,v){this[k]=v;return typeof Q;}}Q.console.log(new C().set(\"a\",1),G8(\"gdkkn\"));",
        ),
    ];
    for (label, body) in bodies {
        let source = light_envelope(body, decoder);
        let code = unsafe_lane(&source);
        assert!(code.contains("\"hello\""), "{label}\n{code}");
        assert!(code.contains("globalThis.console"), "{label}\n{code}");
        node_equal_in_both(label, &source);
    }
}
