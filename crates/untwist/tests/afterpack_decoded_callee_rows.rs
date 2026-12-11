use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{self, node_or_skip, Mode};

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

fn lane(source: &str, unsafe_transforms: bool) -> String {
    Pipeline::new(Options {
        unsafe_transforms,
        unpack: false,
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

fn both_lanes_like_node(label: &str, source: &str) {
    let runs: [Mode<'_>; 2] = [("default", &default_lane), ("unsafe", &unsafe_lane)];
    node_equal(label, source, &runs);
}

fn report(call: &str) -> String {
    format!("try {{ Q.console.log({call}); }} catch (e) {{ Q.console.log(e.name, e.message); }}")
}

#[test]
fn a_chain_of_proven_built_in_methods_on_decoded_strings_decodes() {
    let body = [
        report(&format!(
            "[1, {}][{}]((x) => x + \"!\")[{}](\",\")",
            hidden("hello"),
            hidden("map"),
            hidden("join")
        )),
        report(&format!(
            "{}.padStart(9, \"-\").toUpperCase()",
            hidden("abc")
        )),
        report(&format!(
            "{}[{}](\"\").reverse()[{}](\"\")",
            hidden("stressed"),
            hidden("split"),
            hidden("join")
        )),
        report(&format!("{}.match(/z/).slice(1)", hidden("abc"))),
    ]
    .join(" ");
    let source = enveloped(&body);
    for code in [default_lane(&source), unsafe_lane(&source)] {
        assert!(!code.contains("G8("), "{code}");
    }
    both_lanes_like_node("proven-chain.js", &source);
}

#[test]
fn a_bad_argument_to_a_proven_method_keeps_node_s_message() {
    let body = [
        report(&format!("[1, 2][{}](5)", hidden("map"))),
        report(&format!("{}.padStart(Q.Symbol())", hidden("abc"))),
        report(&format!(
            "[Q.Symbol()][{}]({})",
            hidden("join"),
            hidden(",")
        )),
    ]
    .join(" ");
    let source = enveloped(&body);
    for code in [default_lane(&source), unsafe_lane(&source)] {
        assert!(!code.contains("G8("), "{code}");
    }
    both_lanes_like_node("bad-argument.js", &source);
}

#[test]
fn a_patched_string_method_keeps_the_decoder_call_in_the_default_lane() {
    let body = format!(
        "Q.String.prototype.padStart = 5; {}",
        report(&format!("{}.padStart(9)", hidden("abc")))
    );
    let source = enveloped(&body);
    assert!(default_lane(&source).contains("G8("));
    let runs: [Mode<'_>; 1] = [("default", &default_lane)];
    node_equal("patched-method.js", &source, &runs);
}

#[test]
fn an_unknown_key_keeps_the_decoder_call() {
    let body = [
        report(&format!("{}[{}]()", hidden("abc"), hidden("nope"))),
        report(&format!("{}[Q.unknownKey]()", hidden("abc"))),
        report(&format!("{}()", hidden("abc"))),
    ]
    .join(" ");
    let source = enveloped(&body);
    for code in [default_lane(&source), unsafe_lane(&source)] {
        assert!(code.contains("G8("), "{code}");
    }
    both_lanes_like_node("unknown-key.js", &source);
}

#[test]
fn a_decoded_string_in_a_printed_position_keeps_the_decoder_call() {
    for body in [
        "try { G8(\"gdkkn\")(); } catch (e) { Q.console.log(e.message); }",
        "try { G8(\"gdkkn\").foo(); } catch (e) { Q.console.log(e.message); }",
        "try { new (G8(\"gdkkn\"))(); } catch (e) { Q.console.log(e.message); }",
    ] {
        let source = enveloped(body);
        for code in [default_lane(&source), unsafe_lane(&source)] {
            assert!(code.contains("G8("), "{body}\n{code}");
        }
        both_lanes_like_node("printed-decode.js", &source);
    }
}
