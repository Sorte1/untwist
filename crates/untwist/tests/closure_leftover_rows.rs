use std::path::Path;

use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{self, node_or_skip, Mode};

const HELPERS: &str = "Iterator Helper";
const LEFTOVERS: [&str; 4] = [
    "advanced-es5--for-of-exits-1.js",
    "advanced-es5--block-scoping-1.js",
    "advanced-es5--for-of-closures-1.js",
    "advanced-es5--async-generators-1.js",
];

fn fixture(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/closure")
        .join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|err| panic!("{}: {err}", path.display()))
}

fn transformed(unsafe_transforms: bool, commonjs_goal: bool, text: &str) -> String {
    let options = Options {
        unsafe_transforms,
        commonjs_goal,
        unpack: false,
        jsx: false,
        ..Options::default()
    };
    Pipeline::new(options).run(text).code().to_string()
}

#[test]
fn helpers_only_removed_polyfills_read_go_under_unsafe() {
    for name in LEFTOVERS {
        let code = transformed(true, false, &fixture(name));
        assert!(!code.contains(HELPERS), "{name}: {code}");
        assert!(!code.contains("Expected an object"), "{name}: {code}");
    }
}

#[test]
fn a_helper_the_program_reads_stays() {
    let text = format!(
        "{}\nconsole.log(typeof oa, typeof ma);\n",
        fixture(LEFTOVERS[0])
    );
    let code = transformed(true, false, &text);
    assert!(code.contains(HELPERS), "{code}");
    assert!(!code.contains("callback must be a function"), "{code}");
}

#[test]
fn a_user_function_nothing_reads_stays() {
    let text = format!("{}\nfunction unread(){{return 1}}\n", fixture(LEFTOVERS[0]));
    let code = transformed(true, false, &text);
    assert!(code.contains("function unread()"), "{code}");
}

#[test]
fn the_default_lane_removes_the_polyfills_behind_a_null_binding() {
    let code = transformed(false, false, &fixture(LEFTOVERS[0]));
    assert!(!code.contains("\"Iterator.prototype.map\""), "{code}");
    assert!(code.contains(HELPERS), "{code}");
}

const LATE: &str = "simple-es5--async-await-1.js";

fn behind_a_folded_var(name: &str) -> String {
    format!("var sum = 1 + 1;\n{}\nconsole.log(sum);\n", fixture(name))
}

#[test]
fn a_leading_var_that_folds_does_not_keep_the_polyfills() {
    let code = transformed(false, false, &behind_a_folded_var(LATE));
    assert!(!code.contains("$jscomp.polyfill(\""), "{code}");
}

const LATE_METHODS: [&str; 2] = [
    "T.prototype.first=function(){if(this.C)return this.C.frame;",
    "U.prototype.next=function(",
];

fn defined_last(start: &str) -> String {
    let text = fixture(LEFTOVERS[3]);
    let from = text.find(start).expect("the fixture defines the method");
    let mut depth = 0;
    let length = text[from..]
        .char_indices()
        .find(|(_, ch)| {
            depth += i32::from(*ch == '{') - i32::from(*ch == '}');
            depth == 0 && *ch == '}'
        })
        .map(|(at, _)| at + 1)
        .expect("the method ends");
    let (before, rest) = text.split_at(from);
    let (method, after) = rest.split_at(length);
    format!("{before}{after}\n{method};\n")
}

#[test]
fn a_runtime_method_defined_after_the_user_code_keeps_the_runtime() {
    for start in LATE_METHODS {
        let code = transformed(true, false, &defined_last(start));
        assert!(!code.contains("async function*"), "{start}: {code}");
    }
}

const LOCAL: &str = "simple-es5--class-static-block-1.js";

#[test]
fn an_unread_runtime_goes_in_the_default_lane_where_the_top_level_is_local() {
    let script = transformed(false, false, &fixture(LOCAL));
    assert!(script.contains("$jscomp.getGlobal"), "{script}");
    let commonjs = transformed(false, true, &fixture(LOCAL));
    assert!(!commonjs.contains("$jscomp."), "{commonjs}");
}

#[test]
fn a_direct_eval_keeps_the_runtime_in_the_default_lane() {
    let text = format!(
        "{}\nconsole.log(eval(\"typeof $jscomp\"));\n",
        fixture(LOCAL)
    );
    let code = transformed(false, true, &text);
    assert!(code.contains("$jscomp.getGlobal"), "{code}");
}

fn programs() -> Vec<(String, String)> {
    let mut programs: Vec<(String, String)> = LEFTOVERS
        .iter()
        .chain([&LOCAL])
        .map(|name| (name.to_string(), fixture(name)))
        .collect();
    programs.extend(LATE_METHODS.map(|start| (start.to_string(), defined_last(start))));
    programs.push(("folded var".to_string(), behind_a_folded_var(LATE)));
    programs.push((
        "read helper".to_string(),
        format!(
            "{}\nconsole.log(typeof oa, typeof ma);\n",
            fixture(LEFTOVERS[0])
        ),
    ));
    programs.push((
        "eval".to_string(),
        format!(
            "{}\nconsole.log(eval(\"typeof $jscomp\"));\n",
            fixture(LOCAL)
        ),
    ));
    programs
}

#[test]
fn every_lane_runs_like_node() {
    let Some(node) = node_or_skip() else {
        return;
    };
    let run_safe = |text: &str| transformed(false, false, text);
    let run_unsafe = |text: &str| transformed(true, false, text);
    let modes: [Mode<'_>; 2] = [("default", &run_safe), ("unsafe", &run_unsafe)];
    let wrong = node_rows::mismatches(&node, &programs()[..9], &modes);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn commonjs_output_runs_like_node() {
    let Some(node) = node_or_skip() else {
        return;
    };
    let run_safe = |text: &str| transformed(false, true, text);
    let modes: [Mode<'_>; 1] = [("default", &run_safe)];
    let wrong = node_rows::commonjs_mismatches(&node, &programs(), &modes);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
