use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{self, node_or_skip, Mode};

const ARRAY: &str =
    r#"function A(){const u=["hello","world","aaaaa","push"];A=function(){return u;};return A();}"#;

const SET_UP_AT_ONCE: &str = r#"function L(a){a=a-0;const g=A();let v=g[a];if(L.i===undefined){L.d=function(s){return s.split("").reverse().join("");};L.c={};L.i=true;}const k=g[0];if(L.h!==k){L.c={};L.h=k;}const m=L.c[a];if(m===undefined){v=L.d(v);L.c[a]=v;}else{v=m;}return v;}"#;

struct Row {
    label: &'static str,
    decoder: &'static str,
    program: &'static str,
}

const UNREACHED: [Row; 8] = [
    Row {
        label: "thrown-after-the-others",
        decoder: SET_UP_AT_ONCE,
        program: r#"console.log(L(0),L(1));if(L(2)==="bbbbb"){L("init");}"#,
    },
    Row {
        label: "thrown-before-the-others",
        decoder: SET_UP_AT_ONCE,
        program: r#"if(L(2)==="bbbbb"){L("init");}console.log(L(0),L(1));"#,
    },
    Row {
        label: "two-throws-in-one-branch",
        decoder: SET_UP_AT_ONCE,
        program: r#"console.log(L(0));if(L(2)==="bbbbb"){L("init");L("0x9z");}console.log(L(1));"#,
    },
    Row {
        label: "throws-in-two-branches",
        decoder: SET_UP_AT_ONCE,
        program: r#"console.log(L(0));if(L(2)==="bbbbb"){L("init");}if(L(2)!=="aaaaa"){L("chain");}console.log(L(1));"#,
    },
    Row {
        label: "thrown-in-the-other-arm",
        decoder: SET_UP_AT_ONCE,
        program: r#"console.log(L(2)==="aaaaa"?L(0):L("init"));"#,
    },
    Row {
        label: "a-guard-in-pieces",
        decoder: SET_UP_AT_ONCE,
        program: r#"console.log(L(0));if("x"+L(2)+"y"==="xbbbbby"){L("init");}console.log(L(1));"#,
    },
    Row {
        label: "two-calls-in-a-guard",
        decoder: SET_UP_AT_ONCE,
        program: r#"console.log(L(0));if(L(2)+L(0)!=="aaaaa"+"olleh"){L("init");}console.log(L(1));"#,
    },
    Row {
        label: "pieces-that-match-only-backwards",
        decoder: SET_UP_AT_ONCE,
        program: r#"console.log(L(0));if(L(1)+L(0)==="ollehdlrow"){L("init");}console.log(L(1));"#,
    },
];

const REACHED: [Row; 9] = [
    Row {
        label: "the-guard-holds",
        decoder: SET_UP_AT_ONCE,
        program: r#"console.log(L(0));if(L(2)==="aaaaa"){L("init");}console.log(L(1));"#,
    },
    Row {
        label: "the-guard-is-not-known",
        decoder: SET_UP_AT_ONCE,
        program: r#"console.log(L(0));if(L(2)===process.argv.length+"aaa"){L("init");}console.log(L(1));"#,
    },
    Row {
        label: "a-guard-in-pieces-holds",
        decoder: SET_UP_AT_ONCE,
        program: r#"console.log(L(0));if("x"+L(2)+"y"==="xaaaaay"){L("init");}console.log(L(1));"#,
    },
    Row {
        label: "a-piece-is-not-known",
        decoder: SET_UP_AT_ONCE,
        program: r#"console.log(L(0));if(L(2)+process.argv.length==="aaaaa0"){L("init");}console.log(L(1));"#,
    },
    Row {
        label: "no-guard",
        decoder: SET_UP_AT_ONCE,
        program: r#"console.log(L(0));L("init");console.log(L(1));"#,
    },
    Row {
        label: "caught",
        decoder: SET_UP_AT_ONCE,
        program: r#"console.log(L(0));try{L("init");}catch(e){console.log("caught");}console.log(L(1));"#,
    },
    Row {
        label: "the-guard-itself-throws",
        decoder: SET_UP_AT_ONCE,
        program: r#"console.log(L(0));if(L("init")==="aaaaa"){L("chain");}console.log(L(1));"#,
    },
    Row {
        label: "one-of-two-guards-holds",
        decoder: SET_UP_AT_ONCE,
        program: r#"console.log(L(0));if(L(2)==="bbbbb"){L("init");}if(L(2)==="aaaaa"){L("chain");}console.log(L(1));"#,
    },
    Row {
        label: "pieces-that-match-in-order",
        decoder: SET_UP_AT_ONCE,
        program: r#"console.log(L(0));if(L(0)+L(1)==="ollehdlrow"){L("init");}console.log(L(1));"#,
    },
];

fn source(row: &Row) -> String {
    format!("{}\n{}\n{ARRAY}\n", row.program, row.decoder)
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

fn outputs(
    rows: &[Row],
    unsafe_transforms: bool,
    keep: impl Fn(&str) -> bool,
) -> Vec<(&'static str, String)> {
    rows.iter()
        .map(|row| (row.label, lane(&source(row), unsafe_transforms)))
        .filter(|(_, code)| keep(code))
        .collect()
}

#[test]
fn a_decoder_call_that_throws_only_in_dead_code_does_not_keep_the_decoder() {
    let left = outputs(&UNREACHED, true, |code| code.contains("function A"));
    assert!(left.is_empty(), "{left:#?}");
}

#[test]
fn a_decoder_call_that_may_throw_keeps_the_decoder() {
    let decoded = outputs(&REACHED, true, |code| !code.contains("L(0)"));
    assert!(decoded.is_empty(), "{decoded:#?}");
}

#[test]
fn the_default_lane_does_not_skip_a_throwing_call() {
    let decoded = outputs(&UNREACHED, false, |code| !code.contains("function A"));
    assert!(decoded.is_empty(), "{decoded:#?}");
}

#[test]
fn skipping_a_throwing_call_keeps_what_the_program_prints() {
    let Some(node) = node_or_skip() else {
        return;
    };
    let rows: Vec<_> = UNREACHED
        .iter()
        .chain(&REACHED)
        .map(|row| (row.label.to_string(), source(row)))
        .collect();
    let default_lane = |source: &str| lane(source, false);
    let unsafe_lane = |source: &str| lane(source, true);
    let runs: [Mode<'_>; 2] = [("default", &default_lane), ("unsafe", &unsafe_lane)];
    let wrong = node_rows::mismatches(&node, &rows, &runs);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
