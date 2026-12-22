use std::path::Path;

use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{self, node_or_skip, Mode};

const GENERATORS: &str = "simple-es5--generators-1.js";
const JUMPS: [&str; 2] = [
    "simple-es5--generator-finally-jumps-1.js",
    "advanced-es5--generator-finally-jumps-1.js",
];
const RUNNING: &str = "Generator is already running";

fn fixture(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/closure")
        .join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|err| panic!("{}: {err}", path.display()))
}

fn transformed(unsafe_transforms: bool, text: &str) -> String {
    let options = Options {
        unsafe_transforms,
        unpack: false,
        jsx: false,
        ..Options::default()
    };
    Pipeline::new(options).run(text).code().to_string()
}

fn with_runtime(program: &str) -> String {
    let text = fixture(GENERATORS);
    let end = text.find("function range(").expect("the user code starts");
    format!("{}\n{program}\n", &text[..end])
}

fn runs_like_node(programs: &[(String, String)]) {
    let Some(node) = node_or_skip() else {
        return;
    };
    let run_safe = |text: &str| transformed(false, text);
    let run_unsafe = |text: &str| transformed(true, text);
    let modes: [Mode<'_>; 2] = [("default", &run_safe), ("unsafe", &run_unsafe)];
    let wrong = node_rows::mismatches(&node, programs, &modes);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn breaks_and_continues_through_finally_blocks_come_back_under_unsafe() {
    for name in JUMPS {
        let code = transformed(true, &fixture(name));
        assert!(!code.contains(RUNNING), "{name}: {code}");
        assert!(!code.contains("jumpThroughFinallyBlocks"), "{name}: {code}");
        assert_eq!(code.matches("function*").count(), 2, "{name}: {code}");
        assert!(code.matches("} finally {").count() >= 4, "{name}: {code}");
    }
}

#[test]
fn the_default_lane_keeps_the_state_machines() {
    for name in JUMPS {
        assert!(
            transformed(false, &fixture(name)).contains(RUNNING),
            "{name}"
        );
    }
}

fn kept_programs() -> Vec<(String, String)> {
    [
        (
            "the target is the finally block of an outer region",
            "var log=[];function g(){return $jscomp.generator.createGenerator(g,function(b){switch(b.getNextAddressJsc()){case 1:b.setFinallyBlock(2);b.setFinallyBlock(5);b.jumpThroughFinallyBlocks(2);break;case 5:b.enterFinallyBlock(0,2);log.push(\"in\");b.leaveFinallyBlock(2);break;case 2:b.enterFinallyBlock();log.push(\"out\");b.leaveFinallyBlock(3);break;case 3:return b.return(log.join())}})}console.log(JSON.stringify(g().next()));",
        ),
        (
            "the target lies past the finally block",
            "var log=[];function g(){return $jscomp.generator.createGenerator(g,function(b){switch(b.getNextAddressJsc()){case 1:return b.setFinallyBlock(2),b.yield(1,3);case 3:b.jumpThroughFinallyBlocks(4);break;case 2:b.enterFinallyBlock();log.push(\"fin\");b.leaveFinallyBlock(4);break;case 4:return b.return(log.length)}})}var it=g();it.next();console.log(JSON.stringify(it.next()));",
        ),
    ]
    .into_iter()
    .map(|(label, text)| (label.to_string(), with_runtime(text)))
    .collect()
}

#[test]
fn a_jump_the_runtime_does_not_run_like_a_break_keeps_the_state_machine() {
    let programs = kept_programs();
    for (label, text) in &programs {
        let code = transformed(true, text);
        assert!(code.contains(RUNNING), "{label}: {code}");
    }
    runs_like_node(&programs);
}

fn converted_programs() -> Vec<(String, String)> {
    [
        (
            "a jump to the end runs the finally block and returns",
            "var log=[];function g(a){return $jscomp.generator.createGenerator(g,function(b){switch(b.getNextAddressJsc()){case 1:return b.setFinallyBlock(2),b.yield(1,3);case 3:if(a){b.jumpThroughFinallyBlocks(0);break}log.push(\"on\");case 2:b.enterFinallyBlock();log.push(\"fin\");b.leaveFinallyBlock(4);break;case 4:return b.return(log.join())}})}for(var i=0;i<2;i++){var it=g(i);console.log(JSON.stringify([it.next(),it.next(),it.next()]),log.join())}",
        ),
        (
            "a jump out of a catch block runs the finally block",
            "var log=[];function g(){var n,e;return $jscomp.generator.createGenerator(g,function(b){switch(b.getNextAddressJsc()){case 1:n=0;case 2:if(!(n<3)){b.jumpTo(4);break}b.setCatchFinallyBlocks(5,6);if(n==1)throw\"x\";return b.yield(n,6);case 6:b.enterFinallyBlock();n++;log.push(\"f\"+n);b.leaveFinallyBlock(2);break;case 5:e=b.enterCatchBlock();log.push(e);b.jumpThroughFinallyBlocks(4);break;case 4:return b.return(log.join())}})}var it=g();console.log(JSON.stringify([it.next(),it.next(),it.next()]));",
        ),
    ]
    .into_iter()
    .map(|(label, text)| (label.to_string(), with_runtime(text)))
    .collect()
}

#[test]
fn hand_written_jumps_convert_and_run_like_node() {
    let programs = converted_programs();
    for (label, text) in &programs {
        let code = transformed(true, text);
        assert!(!code.contains(RUNNING), "{label}: {code}");
    }
    runs_like_node(&programs);
}

#[test]
fn the_compiled_jumps_run_like_node() {
    let mut programs: Vec<(String, String)> = JUMPS
        .iter()
        .map(|name| (name.to_string(), fixture(name)))
        .collect();
    for cell in ["simple-es5", "advanced-es5"] {
        for feature in ["generator-finally-break", "generator-for-in"] {
            let name = format!("{cell}--{feature}-1.js");
            programs.push((name.clone(), fixture(&name)));
        }
    }
    runs_like_node(&programs);
}
