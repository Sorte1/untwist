use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{self, node_or_skip, Mode};

const OPQ: &str = "var k = +globalThis.NaN & 7;";

const REGEXP: &str = "const F = ((rc) => ((p, f) => (k ^ 0 || rc)(p, f)))(globalThis.RegExp);";

const INSTANCE: &str =
    "const I = ((G) => ((sk) => ((a, b) => b[sk](a)))(G && G.hasInstance))(globalThis.Symbol);";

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

fn node_equal(label: &str, source: &str, runs: &[Mode<'_>]) {
    let Some(node) = node_or_skip() else {
        return;
    };
    let rows = [(label.to_string(), source.to_string())];
    let wrong = node_rows::mismatches(&node, &rows, runs);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

fn both_lanes(label: &str, source: &str) {
    node_equal(
        label,
        source,
        &[("default", &default_lane), ("unsafe", &unsafe_lane)],
    );
}

fn local(body: &str) -> String {
    format!("var out; (() => {{ {OPQ} {body} }})();")
}

#[test]
fn a_forwarded_built_in_callee_folds_in_the_default_lane() {
    let source = local(&format!(
        "{REGEXP} const X = \"console\"; globalThis[X].log(F(\"a+\", \"g\").test(\"caab\"), F(\"b\").source);"
    ));
    let code = default_lane(&source);
    assert!(!code.contains("k ^"), "{code}");
    both_lanes("regexp-forwarder.js", &source);
}

#[test]
fn an_instance_check_forwarder_does_not_block_the_fold() {
    let source = local(&format!(
        "{REGEXP} {INSTANCE} class A {{}} class B extends A {{}} console.log(I(new B(), A), I({{}}, A), I(new A(), B), F(\"a\").test(\"a\"));"
    ));
    let code = default_lane(&source);
    assert!(!code.contains("k ^"), "{code}");
    both_lanes("instance-forwarder.js", &source);
}

#[test]
fn a_primitive_read_off_an_opaque_branch_does_not_block_the_fold() {
    let source = local(&format!(
        "{REGEXP} out = (k * (k + 3) % 2 === 0 ? globalThis : k).undefined; console.log(out, F(\"x\").test(\"yxz\"));"
    ));
    let code = default_lane(&source);
    assert!(!code.contains("k ^ 0 ||"), "{code}");
    both_lanes("primitive-slot.js", &source);
}

#[test]
fn a_patched_built_in_keeps_the_callee_read_in_the_default_lane() {
    for (label, patch) in [
        (
            "patched-regexp.js",
            "globalThis.RegExp = function (p) { return { test: () => \"patched \" + p }; };",
        ),
        (
            "patched-has-instance.js",
            "Object.defineProperty(Function.prototype, Symbol.hasInstance, { value: () => \"patched\" });",
        ),
    ] {
        let source = local(&format!(
            "{REGEXP} {INSTANCE} {patch} console.log(F(\"a\").test(\"a\"), I(1, Number));"
        ));
        let code = default_lane(&source);
        assert!(code.contains("k ^ 0 ||"), "{label}: {code}");
        node_equal(label, &source, &[("default", &default_lane)]);
    }
}

const DECODER: &str = "(An) => An.split(\"\").map((c) => P(c.charCodeAt(0) + 1)).join(\"\")";

fn hidden(text: &str) -> String {
    let shifted: String = text.chars().map(|c| char::from(c as u8 - 1)).collect();
    format!("G8({})", serde_json::to_string(&shifted).unwrap())
}

fn enveloped(body: &str) -> String {
    format!(
        "((P) => {{ ((G8) => {{ ((Q) => {{ {body} }})(globalThis); }})({DECODER}); }})(\"\"[\"constructor\"][\"fromCharCode\"]);"
    )
}

fn global_method_call() -> String {
    format!(
        "Q.console.log(globalThis[{}].fromCharCode(65, 66), globalThis[{}].keys({{ a: 1, b: 2 }}).length);",
        hidden("String"),
        hidden("Object")
    )
}

#[test]
fn a_decoded_global_built_in_callee_decodes_once_the_decoded_program_is_unpatched() {
    let source = enveloped(&global_method_call());
    for code in [default_lane(&source), unsafe_lane(&source)] {
        assert!(!code.contains("G8("), "{code}");
    }
    both_lanes("decoded-global-callee.js", &source);
}

#[test]
fn a_decoded_global_built_in_callee_stays_encoded_when_the_program_patches_it() {
    let source = enveloped(&format!(
        "Q.String.fromCharCode = 5; try {{ {} }} catch (e) {{ Q.console.log(e.message); }}",
        global_method_call()
    ));
    assert!(default_lane(&source).contains("G8("));
    node_equal(
        "patched-global-callee.js",
        &source,
        &[("default", &default_lane)],
    );
}
