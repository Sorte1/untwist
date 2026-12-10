mod common;

use common::scaling::{assert_scales_linearly, fastest_run};
use untwist::Options;

#[test]
fn a_long_opaque_prelude_is_scanned_in_linear_time() {
    assert_scales_linearly(
        "opaque prelude with many steps",
        2_000,
        |count| {
            format!(
                "(()=>{{var i=+globalThis.undefined>>>4,m=i;{}console.log(m);}})();",
                "m=m*4885+34609>>>0;".repeat(count)
            )
        },
        Options::default,
    );
}

fn light_envelope(body: &str, decoder: &str) -> String {
    format!(
        "((P)=>{{((G8)=>{{((Q)=>{{{body}}})(globalThis)}})({decoder})}})(\"\"[\"constructor\"][\"fromCharCode\"]);"
    )
}

#[test]
fn a_decoder_that_never_finishes_costs_one_budget_for_every_site() {
    let source = |count: usize| {
        let sites: String = (0..count).map(|at| format!("G8({at});")).collect();
        light_envelope(&sites, "An=>{for(let i=0;i<1e9;i++);return \"\"+An;}")
    };
    let small = fastest_run(&source(50), Options::default);
    let large = fastest_run(&source(400), Options::default);
    let ratio = large.ratio_to(small);
    assert!(
        ratio < 2.0,
        "eight times the sites took {large} against {small}: x{ratio:.1}"
    );
}

#[test]
fn a_large_decoder_is_parsed_once_for_all_its_sites() {
    assert_scales_linearly(
        "decoder sites beside a long dead branch",
        250,
        |count| {
            let sites: String = (0..count)
                .map(|at| format!("Q.console.log(G8(\"x{at}\"));"))
                .collect();
            let dead = "An=An+\"y\";".repeat(count);
            light_envelope(&sites, &format!("An=>{{if(An===P){{{dead}}}return An;}}"))
        },
        Options::default,
    );
}
