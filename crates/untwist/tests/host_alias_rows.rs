#[path = "common/host_alias.rs"]
mod host_alias;

use host_alias::{
    decoded, global_routes, hosted, plain_script, rows, transformed, transformed_under_host,
};
use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{self, node_or_skip, Mode};

#[test]
fn every_row_has_a_known_prefix() {
    for (label, _) in rows().into_iter().chain(global_routes()) {
        assert!(
            label.starts_with("dec-") || label.starts_with("ref-"),
            "unexpected row label {label}"
        );
    }
}

#[test]
fn points_to_decodes_what_the_alias_scan_decodes_when_no_route_reaches_a_used_built_in() {
    let all = rows();
    assert!(all.len() >= 50, "found {} rows", all.len());
    let mut wrong = Vec::new();
    for (label, source) in all {
        let expected = label.starts_with("dec-") && decoded(&transformed(false, &source));
        if decoded(&transformed(true, &source)) != expected {
            wrong.push(label);
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}

#[test]
fn points_to_refuses_every_global_object_route() {
    let mut wrong = Vec::new();
    for (label, source) in global_routes() {
        if decoded(&transformed(true, &source)) {
            wrong.push(label);
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}

#[test]
fn the_default_lane_refuses_every_refused_row() {
    let all = rows().into_iter().chain(global_routes());
    for (label, source) in all.filter(|(label, _)| label.starts_with("ref-")) {
        let code = Pipeline::new(Options {
            unpack: false,
            jsx: false,
            ..Options::default()
        })
        .run(&source)
        .code()
        .to_string();
        assert!(!decoded(&code), "{label}:\n{code}");
    }
}

#[test]
fn points_to_output_runs_like_node_under_a_host() {
    let Some(node) = node_or_skip() else {
        return;
    };
    let mut programs = hosted(&rows());
    programs.extend(hosted(&global_routes()));
    let run = |source: &str| transformed_under_host(true, source);
    let modes: [Mode<'_>; 1] = [("points-to", &run)];
    let wrong = node_rows::mismatches(&node, &programs, &modes);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_root_function_of_a_script_the_host_may_call_is_refused() {
    let source = plain_script(
        "function init(){this[k][j]=E;}setTimeout(\"init()\",0);setTimeout(function(){console.log(dec0(0x1),dec0(0x2));},10);",
    );
    let code = transformed(true, &source);
    assert!(!decoded(&code), "{code}");
}

#[test]
fn a_top_level_var_that_may_keep_a_host_value_is_refused() {
    for patch in [
        "var document;document.defaultView[k][j]=E;",
        "var NS=NS||{};NS.view[k][j]=E;",
        "var NS;NS.view[k][j]=E;",
        "var NS=typeof NS!=\"undefined\"?NS:{};NS.view[k][j]=E;",
        "var NS=window.NS||{};NS.view[k][j]=E;",
        "var NS=this.NS||{};NS.view[k][j]=E;",
        "var document=window.document;document.defaultView[k][j]=E;",
        "function get(){return window.NS;}var NS=get()||{};NS.view[k][j]=E;",
        "var NS=window.NS||{};(function(){NS.view[k][j]=E;})();",
        "var document={};window.document.defaultView[k][j]=E;",
        "if(typeof NS==\"undefined\"){function NS(){}}NS.view[k][j]=E;",
        "if(0){function document(){}}document.defaultView[k][j]=E;",
    ] {
        let source = plain_script(&format!("{patch}console.log(dec0(0x1),dec0(0x2));"));
        let code = transformed(true, &source);
        assert!(!decoded(&code), "{patch}\n{code}");
    }
}

#[test]
fn a_top_level_binding_another_given_script_writes_is_refused() {
    let first =
        plain_script("var t={view:{String:{}}};t.view[k][j]=E;console.log(dec0(0x1),dec0(0x2));");
    let second = "host.listen(function(e){t=e;});";
    let options = Options {
        unpack: false,
        jsx: false,
        ..Options::default()
    };
    let alone = Pipeline::new(options.clone())
        .run(&first)
        .code()
        .to_string();
    assert!(decoded(&alone), "{alone}");
    let codes = Pipeline::new(options).run_many(&[&first, second]).codes;
    assert!(!decoded(&codes[0]), "{}", codes[0]);
}
