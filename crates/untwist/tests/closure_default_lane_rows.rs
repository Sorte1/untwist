use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{self, node_or_skip, Mode};

const NAMESPACE: &str = "var $jscomp=$jscomp||{};$jscomp.scope={};";
const REST: &str = "$jscomp.getRestArguments=function(){for(var a=Number(this),b=[],c=a;c<arguments.length;c++)b[c-a]=arguments[c];return b};";
const TEMPLATES: &str = "$jscomp.createTemplateTagFirstArg=function(a){return $jscomp.createTemplateTagFirstArgWithRaw(a,a)};$jscomp.createTemplateTagFirstArgWithRaw=function(a,b){a.raw=b;Object.freeze&&(Object.freeze(a),Object.freeze(b));return a};";

fn transformed(unsafe_transforms: bool, text: &str) -> String {
    let options = Options {
        unsafe_transforms,
        unpack: false,
        jsx: false,
        ..Options::default()
    };
    Pipeline::new(options).run(text).code().to_string()
}

fn with_rest(program: &str) -> String {
    format!("{NAMESPACE}{REST}\n{program}\n")
}

fn with_templates(program: &str) -> String {
    format!("{NAMESPACE}{TEMPLATES}\n{program}\n")
}

fn runs_like_node(programs: &[(&str, String)]) {
    let Some(node) = node_or_skip() else {
        return;
    };
    let programs: Vec<(String, String)> = programs
        .iter()
        .map(|(label, text)| (label.to_string(), text.clone()))
        .collect();
    let run_safe = |text: &str| transformed(false, text);
    let run_unsafe = |text: &str| transformed(true, text);
    let modes: [Mode<'_>; 2] = [("default", &run_safe), ("unsafe", &run_unsafe)];
    let wrong = node_rows::mismatches(&node, &programs, &modes);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

const INFINITY_LOOP: &str = "var fns=[];for(var o={Infinity:0};o.Infinity<2;o={Infinity:o.Infinity},o.Infinity++)fns.push(function(a){return function(){return a.Infinity}}(o)),fns.push(1/0);\nconsole.log(fns.map(function(f){return typeof f==\"function\"?f():f}).join());";

#[test]
fn a_loop_property_named_infinity_stays_a_property() {
    let text = format!("{NAMESPACE}\n{INFINITY_LOOP}\n");
    for lane in [false, true] {
        let code = transformed(lane, &text);
        assert!(!code.contains("let Infinity"), "{code}");
    }
    runs_like_node(&[("infinity loop", text)]);
}

#[test]
fn a_loop_object_becomes_let_bindings_in_the_default_lane() {
    let text = format!(
        "{NAMESPACE}\nvar fns=[];for(var o={{i:0}};o.i<3;o={{i:o.i}},o.i++)fns.push(function(a){{return function(){{return a.i}}}}(o));\nconsole.log(fns.map(function(f){{return f()}}).join());\n"
    );
    let code = transformed(false, &text);
    assert!(code.contains("for (let i = 0;"), "{code}");
    runs_like_node(&[("loop", text)]);
}

#[test]
fn an_infinite_literal_prints_as_a_division_where_infinity_is_shadowed() {
    let text = "function f(Infinity, NaN){return [1e999, -1e999, 1/0, Infinity, NaN, 0/0].join(\",\")}\nconsole.log(f(3, 4));\n";
    for lane in [false, true] {
        let code = transformed(lane, text);
        assert!(!code.contains("return [Infinity"), "{code}");
    }
    let plain = transformed(false, "console.log([1e999, 0/0].join());\n");
    assert!(plain.contains("Infinity"), "{plain}");
    runs_like_node(&[("shadowed Infinity", text.to_string())]);
}

#[test]
fn a_tag_that_lists_its_strings_keeps_the_template_object_in_the_default_lane() {
    let text = with_templates(
        "var T=$jscomp.createTemplateTagFirstArg([\"a\",\"b\"]);\nfunction tag(s){return Object.keys(s).join()+\" \"+(s.raw===s)}\nconsole.log(tag(T,1));",
    );
    let code = transformed(false, &text);
    assert!(code.contains("createTemplateTagFirstArg(["), "{code}");
    let Some(node) = node_or_skip() else {
        return;
    };
    let run_safe = |text: &str| transformed(false, text);
    let modes: [Mode<'_>; 1] = [("default", &run_safe)];
    let wrong = node_rows::mismatches(&node, &[("listing tag".to_string(), text)], &modes);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_tag_that_only_indexes_its_strings_becomes_a_tagged_template_in_the_default_lane() {
    let text = with_templates(
        "var T=$jscomp.createTemplateTagFirstArg([\"a\",\"b\",\"c\"]);\nfunction tag(s,x,y){var out=\"\";for(var i=0;i<s.length;i++)out+=s[i]+s.raw[i]+\"|\";return out+s.raw.length+x+y}\nconsole.log(tag(T,1,2));",
    );
    let code = transformed(false, &text);
    assert!(code.contains("tag`a${1}b${2}c`"), "{code}");
    runs_like_node(&[("indexing tag", text)]);
}

#[test]
fn a_template_object_read_before_its_declaration_runs_is_kept() {
    let text = with_templates(
        "function kind(s){return typeof s}function early(){return kind(T1,1)}console.log(early());\nvar T1=$jscomp.createTemplateTagFirstArg([\"a\",\"b\"]);console.log(early());",
    );
    for lane in [false, true] {
        let code = transformed(lane, &text);
        assert!(code.contains("createTemplateTagFirstArg(["), "{code}");
    }
    runs_like_node(&[("early read", text)]);
}

#[test]
fn rest_parameters_are_not_added_where_node_rejects_them() {
    let programs = [
        (
            "duplicate parameters",
            with_rest("function f(a,a){var r=$jscomp.getRestArguments.apply(2,arguments);return a+\":\"+r.join(\",\")}console.log(f(1,2,3,4));"),
        ),
        (
            "parameter named like the rest",
            with_rest("function f(r){var r=$jscomp.getRestArguments.apply(1,arguments);return r.join()}console.log(f(1,2,3));"),
        ),
        (
            "accessors",
            with_rest("var o={get x(){var r=$jscomp.getRestArguments.apply(0,arguments);return r.length},set y(v){var r=$jscomp.getRestArguments.apply(1,arguments);this.n=v+r.length}};o.y=4;console.log(o.x,o.n);"),
        ),
    ];
    for (label, text) in &programs {
        for lane in [false, true] {
            let code = transformed(lane, text);
            assert!(!code.contains("...r"), "{label}: {code}");
        }
    }
    runs_like_node(&programs);
}

#[test]
fn rest_arguments_become_a_rest_parameter_in_the_default_lane() {
    let text = with_rest(
        "function f(a){var r=$jscomp.getRestArguments.apply(1,arguments);return a+\":\"+r.join(\",\")}console.log(f(1,2,3));",
    );
    let code = transformed(false, &text);
    assert!(code.contains("function f(a, ...r)"), "{code}");
    runs_like_node(&[("rest", text)]);
}
