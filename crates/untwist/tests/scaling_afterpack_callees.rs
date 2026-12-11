mod common;

use common::scaling::assert_scales_linearly;
use untwist::Options;

const OPQ: &str = "var K = +globalThis.NaN & 7; globalThis.console.log(\"key\", K);";
const DEEP_OR: usize = 17;

fn default_lane() -> Options {
    Options {
        unpack: false,
        ..Options::default()
    }
}

fn unsafe_lane() -> Options {
    Options {
        unpack: false,
        unsafe_transforms: true,
        ..Options::default()
    }
}

fn deep_or_calls(count: usize) -> String {
    let callee = vec!["f"; DEEP_OR].join(" || ");
    let calls: String = (0..count)
        .map(|index| format!("s += ({callee})({index});\n"))
        .collect();
    format!(
        "(() => {{ {OPQ} let s = 0; function f(a) {{ return a; }}\n{calls}console.log(s); }})();"
    )
}

fn calls_of_one_binding(count: usize) -> String {
    let calls: String = (0..count).map(|index| format!("f({index});\n")).collect();
    format!("(() => {{ {OPQ} let s = 0; function f(a) {{ s += a; }}\n{calls}console.log(s); }})();")
}

fn assigned_once_bindings(count: usize) -> String {
    let lines: String = (0..count)
        .map(|index| {
            format!("let f{index}; f{index} = function (a) {{ return a; }}; f{index}({index});\n")
        })
        .collect();
    format!("(() => {{ {OPQ}\n{lines}}})();")
}

#[test]
fn deep_or_callees_cost_linear_time() {
    assert_scales_linearly("(f || ... || f)(i) x N", 25, deep_or_calls, default_lane);
}

#[test]
fn calls_of_one_binding_cost_linear_time() {
    assert_scales_linearly("f(i) x N", 12_000, calls_of_one_binding, default_lane);
    assert_scales_linearly("f(i) x N", 12_000, calls_of_one_binding, unsafe_lane);
}

#[test]
fn bindings_assigned_once_cost_linear_time() {
    assert_scales_linearly(
        "let fI; fI = function; fI(I) x N",
        15_000,
        assigned_once_bindings,
        default_lane,
    );
}

fn global_keys_and_bindings(count: usize) -> String {
    let heads: String = (0..count).map(|index| format!("var f{index};\n")).collect();
    let lines: String = (0..count)
        .map(|index| format!("f{index} = function (a) {{ return a; }}; s += globalThis[k] + globalThis[k] + globalThis[k] | 0;\n"))
        .collect();
    format!(
        "const k = \"x\"; var s = 0;\n{heads}(() => {{ {OPQ}\n{lines}globalThis.console.log(s, (K ^ 0 || f1)(1)); }})();"
    )
}

#[test]
fn computed_global_keys_and_top_level_bindings_cost_linear_time() {
    assert_scales_linearly(
        "var fI; fI = function; globalThis[k] x N",
        8_000,
        global_keys_and_bindings,
        unsafe_lane,
    );
}
