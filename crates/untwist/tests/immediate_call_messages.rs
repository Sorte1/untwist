use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{self, node_or_skip, Mode};

const ROWS: [(&str, &str); 7] = [
    (
        "called",
        "try { (function(){return 1})()() } catch(e){ console.log(e.message) }",
    ),
    (
        "constructed",
        "try { new (function(){return 1}()) } catch(e){ console.log(e.message) }",
    ),
    (
        "method",
        "try { (function(){return 1})().x() } catch(e){ console.log(e.message) }",
    ),
    (
        "iterated",
        "try { for (var c of function(){return 1}()) {} } catch(e){ console.log(e.message) }",
    ),
    (
        "destructured",
        "try { var {k} = function(){return null}() } catch(e){ console.log(e.message) }",
    ),
    (
        "member-destructured",
        "try { var {k2} = function(s,h){return s+h}(1,2).x } catch(e){ console.log(e.message) }",
    ),
    (
        "tagged",
        "try { (function(){return 1})()`t` } catch(e){ console.log(e.message) }",
    ),
];

fn transformed(unsafe_transforms: bool, source: &str) -> String {
    let options = Options {
        unsafe_transforms,
        unpack: false,
        jsx: false,
        ..Options::default()
    };
    Pipeline::new(options).run(source).code().to_string()
}

#[test]
fn an_immediate_call_whose_result_v8_names_keeps_the_message_text_in_both_lanes() {
    let Some(node) = node_or_skip() else {
        return;
    };
    let programs: Vec<(String, String)> = ROWS
        .iter()
        .map(|(label, program)| (label.to_string(), program.to_string()))
        .collect();
    let run_safe = |source: &str| transformed(false, source);
    let run_unsafe = |source: &str| transformed(true, source);
    let modes: [Mode<'_>; 2] = [("default", &run_safe), ("unsafe", &run_unsafe)];
    let wrong = node_rows::mismatches(&node, &programs, &modes);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
