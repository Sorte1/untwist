use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{node_or_skip, printed};

const ONE_BLOCK: &str = include_str!("data/protection_constants/one-block.js");
const DECODED: &str = "console.log(\"test\");";
const START: &str = "-0x24b3+-0x1668+-0x1*-0x3b1b";
const LOOP_START: &str = "for(var v=-0x24b3+-0x1668+-0x1*-0x3b1b;";
const NAMES: &str = "var Q=[g(0x472,'0x46d','0x466','0x468','0x464')";
const CONSOLE: &str =
    "L=M[g(0x46e,0x46d,0x46e,0x467,0x470)]=M[g(0x470,0x46d,'0x467',0x467,'0x46b')]||{}";
const LOOP_BODY: &str = "z=Q[v],I=L[z]||j;";
const LOOP_END: &str = "L[z]=j;}});";
const SEEN: &str = ";console.log(typeof globalThis.seen);";
const PINNED_CONSOLE: &str = "for (const key of ['log', 'warn', 'info', 'error', 'exception', 'table', 'trace']) Object.defineProperty(console, key, { value: console[key] ?? console.log, writable: false, configurable: false });\n";
const HIT: &str = ";function hit(){globalThis.seen=1;return 0}";

const SILENT: &str = "exit 0\n--\nexit 0\n--\n";

const LOOP_OVER_A_GLOBAL_LIST: &str =
    "function a(){var h=['s1','log','9s0','done'];a=function(){return h;};return a();}
function b(c,d){c=c-0;var e=a();return e[c];}
names=['x','y'];
for(var i=START;i<names.length;i++){console[b(1)](names[i]);}
console[b(1)](b(3));
";

const GAINED: [(&str, &str); 5] = [
    ("one block", ONE_BLOCK),
    (
        "functions",
        include_str!("data/protection_constants/functions.js"),
    ),
    (
        "greeting",
        include_str!("data/protection_constants/greeting.js"),
    ),
    (
        "debug protection",
        include_str!("data/protection_constants/debug-protection.js"),
    ),
    (
        "two rounds",
        include_str!("data/protection_constants/two-rounds.js"),
    ),
];

const PROTECTION_LEFT: [&str; 5] = [
    "(((.+)+)+)+$",
    "__proto__",
    "debu",
    "\"exception\"",
    "return (function() ",
];

const MATCHING_STARTS: [&str; 10] = [
    "+2+-2",
    "- -1+-1",
    START,
    "0",
    "1-1",
    "-5+5",
    "0*5",
    "(2-2)*3",
    "0.1+0.2-0.30000000000000004",
    "(0,0)+0",
];

const REFUSED_STARTS: [&str; 36] = [
    "+2+-1",
    "- -1+0",
    "+1*+1",
    "+2+ +1",
    "+0.5+ +0.5",
    "-0",
    "0*-1",
    "0x3*0x2-0x5",
    "0x7*0x1",
    "2-3",
    "0/0",
    "1/0",
    "1/2",
    "1e20*10",
    "0.1+0.2-0.3",
    "2**0-1",
    "'5'-5",
    "0+''",
    "''+0",
    "'0'+0",
    "[]*1",
    "NaN-NaN",
    "undefined-0",
    "0*hit()",
    "0*(globalThis.seen=1)",
    "0*{valueOf(){globalThis.seen=1;return 1}}",
    "eval('0')-0",
    "4294967295+1",
    "true-1",
    "Number(1n-1n)-0",
    "0*1n",
    "1>>1",
    "-1>>>31",
    "~-1+0",
    "4%2",
    "-4%2",
];

fn output(source: &str, unsafe_transforms: bool) -> String {
    Pipeline::new(Options {
        unsafe_transforms,
        ..Options::default()
    })
    .run(source)
    .code()
    .trim_end()
    .to_string()
}

fn once(source: &str, from: &str, to: &str) -> String {
    assert_eq!(source.matches(from).count(), 1, "{from}");
    source.replace(from, to)
}

fn starting_at(start: &str) -> String {
    once(ONE_BLOCK, START, start)
}

fn is_decoded(code: &str) -> bool {
    !code.contains("obfj") && !code.contains("obfz(")
}

fn prints_the_same(rows: &[(String, String)]) {
    let Some(node) = node_or_skip() else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    for (label, source) in rows {
        let run = |code: &str| printed(&node, dir.path(), &format!("{PINNED_CONSOLE}{code}"));
        let expected = run(source);
        assert!(
            expected.as_ref().is_ok_and(|text| text != SILENT),
            "{label}: {expected:?}"
        );
        for unsafe_transforms in [false, true] {
            let code = output(source, unsafe_transforms);
            let actual = run(&code);
            assert_eq!(
                expected, actual,
                "{label}, unsafe {unsafe_transforms}:\n{code}"
            );
        }
    }
}

fn changed_blocks() -> Vec<(&'static str, String)> {
    let shown = format!("{ONE_BLOCK}{SEEN}");
    let marked_loop = format!("globalThis.seen=1;{LOOP_START}");
    let marked_body = format!("{LOOP_BODY}globalThis.seen=1;");
    vec![
        ("before the loop", once(&shown, LOOP_START, &marked_loop)),
        ("in the loop", once(&shown, LOOP_BODY, &marked_body)),
        (
            "in the array",
            once(&shown, NAMES, "var Q=[(globalThis.seen=1,'log')"),
        ),
        (
            "at the end",
            once(&shown, LOOP_END, "L[z]=j;}globalThis.seen=1;});"),
        ),
        (
            "decoder name in the list",
            once(ONE_BLOCK, NAMES, "var Q=['ob'+'fz'"),
        ),
        (
            "decoder name as the key",
            once(ONE_BLOCK, CONSOLE, "L=M['ob'+'fz']=M['ob'+'fz']||{}"),
        ),
        (
            "another joined key",
            once(ONE_BLOCK, CONSOLE, "L=M['con'+'sol']=M['con'+'sol']||{}"),
        ),
        (
            "another joined name",
            once(ONE_BLOCK, NAMES, "var Q=['lo'+'G'"),
        ),
        (
            "text joined with a number",
            once(ONE_BLOCK, NAMES, "var Q=['lo'+9"),
        ),
        (
            "counts by two",
            once(ONE_BLOCK, ";v++){var j=", ";v+=1*2){var j="),
        ),
    ]
}

fn unchanged_blocks() -> Vec<(&'static str, String)> {
    let shown = format!("{ONE_BLOCK}{SEEN}");
    vec![
        ("only the shown line", shown.clone()),
        ("seen set outside", format!("globalThis.seen=1;{shown}")),
        ("a function more", format!("{ONE_BLOCK}{HIT}{SEEN}")),
        (
            "joined console",
            once(ONE_BLOCK, CONSOLE, "L=M['con'+'sole']=M['con'+'sole']||{}"),
        ),
        ("joined log", once(ONE_BLOCK, NAMES, "var Q=['lo'+'g'")),
    ]
}

fn labelled(rows: Vec<(&'static str, String)>) -> Vec<(String, String)> {
    rows.into_iter()
        .map(|(label, source)| (label.to_string(), source))
        .collect()
}

#[test]
fn gained_files_decode_in_one_run_by_default() {
    for (label, source) in GAINED {
        let code = output(source, false);
        let left: Vec<&&str> = PROTECTION_LEFT
            .iter()
            .filter(|print| code.contains(**print))
            .collect();
        assert!(is_decoded(&code) && left.is_empty(), "{label}:\n{code}");
        assert_eq!(output(&code, false), code, "{label}");
    }
}

#[test]
fn gained_files_print_the_same() {
    let rows: Vec<_> = GAINED
        .iter()
        .map(|(label, source)| ((*label).to_string(), (*source).to_string()))
        .collect();
    prints_the_same(&rows);
}

#[test]
fn a_loop_start_that_adds_up_to_zero_is_the_template() {
    for start in MATCHING_STARTS {
        assert_eq!(output(&starting_at(start), false), DECODED, "{start}");
    }
}

#[test]
fn any_other_loop_start_keeps_the_block() {
    for start in REFUSED_STARTS {
        let code = output(&format!("{}{HIT}{SEEN}", starting_at(start)), false);
        assert!(!is_decoded(&code), "{start}:\n{code}");
    }
}

#[test]
fn every_loop_start_prints_the_same() {
    let rows: Vec<_> = MATCHING_STARTS
        .iter()
        .chain(&REFUSED_STARTS)
        .map(|start| {
            let source = format!("{}{HIT}{SEEN}", starting_at(start));
            ((*start).to_string(), source)
        })
        .collect();
    prints_the_same(&rows);
}

#[test]
fn a_block_that_does_something_else_is_kept() {
    for (label, source) in changed_blocks() {
        let code = output(&source, false);
        assert!(!is_decoded(&code), "{label}:\n{code}");
    }
}

#[test]
fn an_unchanged_block_decodes_beside_other_code() {
    for (label, source) in unchanged_blocks() {
        let code = output(&source, false);
        assert!(is_decoded(&code), "{label}:\n{code}");
    }
}

#[test]
fn changed_and_unchanged_blocks_print_the_same() {
    prints_the_same(&labelled(changed_blocks()));
    prints_the_same(&labelled(unchanged_blocks()));
}

fn loop_from(start: &str) -> String {
    once(LOOP_OVER_A_GLOBAL_LIST, "START", start)
}

#[test]
fn a_counter_starting_at_a_long_sum_of_number_literals_is_a_number() {
    for start in [
        "1+1+1+1+1+1+-6",
        "1+1+1+1+1+1+1+1+1+-9",
        "0xaf7*-0x1+-0x646+0x22d5+-6829*-1+-11333",
    ] {
        let source = loop_from(start);
        let code = output(&source, false);
        assert!(code.contains("console.log(\"done\")"), "{start}:\n{code}");
        prints_the_same(&[(start.to_string(), source)]);
    }
}

#[test]
fn a_counter_starting_at_a_long_sum_with_text_in_it_is_not_a_number() {
    for start in ["1+1+1+1+1+1+1+-7+''", "''+1+1+1+1+1+1+1+-7"] {
        let source = loop_from(start);
        let code = output(&source, false);
        assert!(!code.contains("\"done\")"), "{start}:\n{code}");
        prints_the_same(&[(start.to_string(), source)]);
    }
}
