use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{self, node_or_skip, Mode};

const RUNTIME: &str = "var $jscomp=$jscomp||{};$jscomp.scope={};$jscomp.arrayIteratorImpl=function(c){var d=0;return function(){return d<c.length?{done:!1,value:c[d++]}:{done:!0}}};$jscomp.arrayIterator=function(c){return{next:$jscomp.arrayIteratorImpl(c)}};$jscomp.makeIterator=function(c){var d=typeof Symbol!=\"undefined\"&&Symbol.iterator&&c[Symbol.iterator];if(d)return d.call(c);if(typeof c.length==\"number\")return $jscomp.arrayIterator(c);throw Error(String(c)+\" is not an iterable or ArrayLike\");};$jscomp.arrayFromIterator=function(c){for(var d,e=[];!(d=c.next()).done;)e.push(d.value);return e};";

const MAKE: &str = "$jscomp.makeIterator)";

fn transformed(unsafe_transforms: bool, text: &str) -> String {
    let options = Options {
        unsafe_transforms,
        unpack: false,
        jsx: false,
        ..Options::default()
    };
    Pipeline::new(options).run(text).code().to_string()
}

fn program(body: &str) -> String {
    format!("{RUNTIME}\n{body}\n")
}

fn runs_like_node_in(lanes: &[bool], programs: &[(&str, String)]) {
    let Some(node) = node_or_skip() else {
        return;
    };
    let programs: Vec<(String, String)> = programs
        .iter()
        .map(|(label, text)| (label.to_string(), text.clone()))
        .collect();
    let run_safe = |text: &str| transformed(false, text);
    let run_unsafe = |text: &str| transformed(true, text);
    let mut modes: Vec<Mode<'_>> = Vec::new();
    if lanes.contains(&false) {
        modes.push(("default", &run_safe));
    }
    if lanes.contains(&true) {
        modes.push(("unsafe", &run_unsafe));
    }
    let wrong = node_rows::mismatches(&node, &programs, &modes);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

fn runs_like_node(programs: &[(&str, String)]) {
    runs_like_node_in(&[false, true], programs);
}

const SWAP: &str = "function swap(c){var d=(0,$jscomp.makeIterator)(c);c=d.next().value;return[d.next().value,c]}console.log(swap([1,2]).join(\",\"));";

#[test]
fn an_iterator_read_inline_after_the_run_becomes_a_parameter_pattern_under_unsafe() {
    let text = program(SWAP);
    let code = transformed(true, &text);
    assert!(code.contains("function swap([c, d])"), "{code}");
    assert!(!code.contains(MAKE), "{code}");
    runs_like_node(&[("swap", text)]);
}

#[test]
fn an_iterator_that_takes_the_last_value_joins_the_pattern_under_unsafe() {
    let text = program(
        "function pt(c,d){var f=(0,$jscomp.makeIterator)(d===void 0?[]:d);d=f.next().value;f=f.next().value;return c+(d||0)+(f||0)}console.log(pt(1,[2,3]),pt(1));",
    );
    let code = transformed(true, &text);
    assert!(code.contains("[d, f] = d === undefined ? [] : d"), "{code}");
    assert!(!code.contains(MAKE), "{code}");
    runs_like_node(&[("reuse", text)]);
}

#[test]
fn an_inline_read_after_other_code_keeps_the_iterator() {
    let programs = [
        (
            "read after a call",
            program("function late(c){var d=(0,$jscomp.makeIterator)(c);c=d.next().value;return[g(),d.next().value,c]}function g(){return 0}console.log(late([1,2]).join(\",\"));"),
        ),
        (
            "reused iterator read by a hoisted function",
            program("function pt(c){var f=(0,$jscomp.makeIterator)(c);c=f.next().value;f=f.next().value;return h();function h(){return c+f}}console.log(pt([1,2]));"),
        ),
    ];
    for (label, text) in &programs {
        let code = transformed(true, text);
        assert!(code.contains(MAKE), "{label}: {code}");
    }
    runs_like_node(&programs);
}

#[test]
fn a_parameter_pattern_is_not_made_where_the_function_needs_simple_parameters() {
    let programs = [
        (
            "use strict",
            program("function s(c){\"use strict\";var d=(0,$jscomp.makeIterator)(c);c=d.next().value;return[d.next().value,c]}console.log(s([1,2]).join(\",\"));"),
        ),
        (
            "arguments",
            program("function s(c){var d=(0,$jscomp.makeIterator)(c);c=d.next().value;return[d.next().value,c,arguments.length]}console.log(s([1,2]).join(\",\"));"),
        ),
        (
            "setter",
            program("var o={set v(c){var d=(0,$jscomp.makeIterator)(c);c=d.next().value;this.r=[d.next().value,c]}};o.v=[1,2];console.log(o.r.join(\",\"));"),
        ),
    ];
    for (label, text) in &programs {
        let code = transformed(true, text);
        assert!(!code.contains("([c, d])"), "{label}: {code}");
    }
    runs_like_node(&programs);
}

#[test]
fn nested_array_and_object_reads_become_one_pattern() {
    let text = program(
        "var data={list:[{id:7,tags:[\"t1\",\"t2\"]}]},$d19=(0,$jscomp.makeIterator)(data.list),$d20=$d19.next().value,id=$d20.id,$d21=(0,$jscomp.makeIterator)($d20.tags);$d21.next();var second=$d21.next().value;console.log(id,second);",
    );
    let code = transformed(true, &text);
    assert!(code.contains("[{ id, tags: [, second] }]"), "{code}");
    runs_like_node(&[("nested", text)]);
}

#[test]
fn object_reads_from_a_temporary_become_an_object_pattern_in_the_default_lane() {
    let text = program(
        "function obj(){var t={a:1,b:{c:2},q:3},x=t.a,u=t.b,v=u===void 0?{c:3}:u,c=v.c,y=t[\"q\"];return x+c+y}console.log(obj());",
    );
    let code = transformed(false, &text);
    assert!(code.contains("var { a: x, b: { c } = { c: 3 }, "), "{code}");
    assert!(!code.contains("} = t;"), "{code}");
    runs_like_node(&[("object", text)]);
}

#[test]
fn a_computed_key_read_becomes_a_computed_property_under_unsafe() {
    let text = program(
        "function obj(k){var t={a:1,q:3},x=t.a,u=t[k],w=u===void 0?5:u;return x+w}console.log(obj(\"a\"),obj(\"z\"));",
    );
    let code = transformed(true, &text);
    assert!(code.contains("[k]: w = 5"), "{code}");
    runs_like_node(&[("computed key", text)]);
}

#[test]
fn a_default_keeps_an_anonymous_function_unnamed_in_the_default_lane() {
    let text = program(
        "function named(){var t={},u=t.f,f=u===void 0?function(){}:u;return JSON.stringify(f.name)}console.log(named());\nvar it=(0,$jscomp.makeIterator)([void 0]),g0=it.next().value,g=g0===void 0?function(){}:g0;console.log(JSON.stringify(g.name));",
    );
    let code = transformed(false, &text);
    assert!(code.contains("f = (0, function"), "{code}");
    assert!(code.contains("[g = (0, function"), "{code}");
    runs_like_node_in(&[false], &[("unnamed default", text)]);
}

#[test]
fn a_top_level_temporary_stays_in_the_default_lane() {
    let text =
        program("var top={a:1,b:2},ta=top.a,tb=top.b;console.log(ta,tb,typeof globalThis.top);");
    let code = transformed(false, &text);
    assert!(code.contains("top"), "{code}");
    let unsafe_code = transformed(true, &text);
    assert!(
        unsafe_code.contains("var { a: ta, b: tb } = {"),
        "{unsafe_code}"
    );
    runs_like_node_in(&[false], &[("top level", text)]);
}

#[test]
fn a_written_or_misplaced_holder_keeps_its_reads() {
    let programs = [
        (
            "written holder",
            program("function w(){var t={a:1},x=t.a;t={a:2};return x+t.a}console.log(w());"),
        ),
        (
            "holder before another element",
            program("function n(s){var it=(0,$jscomp.makeIterator)(s),h=it.next().value,k=it.next().value,x=h.a;return x+k}console.log(n([{a:1},2]));"),
        ),
        (
            "getter order",
            program("function g(){var log=[],s={get a(){log.push(\"a\");return{get b(){log.push(\"b\");return 1}}},get c(){log.push(\"c\");return 2}},t=s,u=t.a,c=t.c,b=u.b;return log.join()+b+c}console.log(g());"),
        ),
    ];
    for (label, text) in &programs {
        let code = transformed(true, text);
        assert!(!code.contains("{ a: {"), "{label}: {code}");
    }
    runs_like_node(&programs);
}
