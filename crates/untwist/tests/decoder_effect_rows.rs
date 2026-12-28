#[path = "common/decoder_effects.rs"]
mod decoder_effects;

use decoder_effects::{
    builtin_effect_rows, default_lane, effect_rows, endless_rows, keeps_the_rotator, second_unit,
    unit, unsafe_lane, ARRAY, END, LOG, NEEDS_THE_BUILT_IN_PREMISE, ROTATOR,
};
use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{self, node_or_skip, Mode};

const BESIDE_A_PROTECTION: &str = include_str!("data/uncalled_rotator_beside_protection.txt");

fn ordinary_rows() -> [(&'static str, String); 9] {
    [
        ("plain", format!("{}{END}", unit(""))),
        ("code before", format!("console.log('start');\n{}{END}", unit(""))),
        ("import before", format!("import x from 'node:fs';\n{}{END}", unit(""))),
        ("in a wrapper", format!("(function(){{{}{END}}})();\n", unit(""))),
        (
            "in a function",
            format!("function f(){{{}return 1}}\nf();f();{END}", unit("")),
        ),
        ("dead alias", format!("{}var z=L;\n{END}", unit(""))),
        ("two units", format!("{}{}{END}", unit(""), second_unit(""))),
        (
            "call in a dead branch",
            format!("{}if(false){{console.log(L(0));}}\n{END}", unit("")),
        ),
        (
            "built-in replaced later",
            format!("{}String.prototype.charCodeAt=function(){{return 1;}};\nconsole.log('a'.charCodeAt(0));\n", unit("")),
        ),
    ]
}

fn live_call_rows() -> Vec<(String, String)> {
    let calls = "console.log(L(2));\n";
    effect_rows()
        .into_iter()
        .chain(builtin_effect_rows())
        .filter(|(_, source)| source.contains(ROTATOR) && !source.contains("(B,6)"))
        .map(|(label, source)| {
            let called = source.replacen(ARRAY, &format!("{ARRAY}{calls}"), 1);
            (label, called)
        })
        .collect()
}

fn late(effect: &str) -> String {
    format!(
        "{}function L(a,b){{{effect}a=a-0;var c=A();var d=c[a];return d;}}\n{ARRAY}",
        ROTATOR
            .replace("d=a();", "d=a(),k=0;")
            .replace("{try{", "{k++;try{")
            .replace("c(0)", "c(0,k)")
            .replace("e===b", "e===b&&k>110000")
    )
}

fn late_rows() -> Vec<(String, String)> {
    let effects = [
        ("write to a built-in", "if(b>105000)Math.zed=1;", "Math.zed"),
        (
            "write through this",
            "if(b>105000)this.zed=1;",
            "globalThis.zed",
        ),
        (
            "write to a prototype",
            "if(b>105000)''['constructor']['prototype'].zed=1;",
            "''.zed",
        ),
        (
            "write through a local",
            "var m=[]['__pro'+'to__'];if(b>105000)m.zed=1;",
            "[].zed",
        ),
        (
            "code text",
            "if(b>105000)Function('zed=1')();",
            "globalThis.zed",
        ),
        (
            "code text by a local",
            "var f=''['sub']['constructor'];if(b>105000)f('zed=1')();",
            "globalThis.zed",
        ),
        (
            "a definer",
            "if(b>105000)Object.defineProperty(Math,'zed',{value:1});",
            "Math.zed",
        ),
        (
            "a freeze",
            "if(b>105000)Object.freeze(Math);",
            "Object.isFrozen(Math)",
        ),
        (
            "a delete",
            "if(b>105000)delete Math.abs;",
            "typeof Math.abs",
        ),
        ("a pattern", "if(b>105000)[Math.zed]=[1];", "Math.zed"),
        (
            "a loop head",
            "if(b>105000)for(Math.zed of [1]);",
            "Math.zed",
        ),
        (
            "a throw",
            "if(b>105000&&b<105002)throw Math.zed=1;",
            "Math.zed",
        ),
        ("a log", "if(b==105001)console.log('late');", "1"),
        (
            "a method that writes",
            "if(b==105001)[].constructor.prototype.push('x');",
            "Array.prototype.length",
        ),
        (
            "a call of eval",
            "if(b==105001)eval('zed=1');",
            "globalThis.zed",
        ),
        (
            "a delete of its own reach",
            "if(b==105001)delete ''.constructor.prototype.charAt;",
            "typeof ''.charAt",
        ),
        (
            "a tagged template",
            "if(b==105001)[].constructor.prototype.push`x`;",
            "Array.prototype.length",
        ),
    ];
    effects
        .into_iter()
        .map(|(label, effect, seen)| {
            let source = format!("{}console.log('end',{seen});\n", late(effect));
            (label.to_string(), source)
        })
        .collect()
}

fn assert_like_node(rows: &[(String, String)], mode: Mode<'_>) {
    let Some(node) = node_or_skip() else {
        return;
    };
    let wrong = node_rows::mismatches(&node, rows, &[mode]);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn an_effect_of_a_decoder_only_its_rotator_calls_is_kept() {
    assert_like_node(&effect_rows(), ("default", &default_lane));
    assert_like_node(&builtin_effect_rows(), ("default", &default_lane));
}

#[test]
fn an_effect_of_a_decoder_only_its_rotator_calls_is_kept_under_unsafe() {
    let rows: Vec<(String, String)> = effect_rows()
        .into_iter()
        .filter(|(label, _)| !NEEDS_THE_BUILT_IN_PREMISE.contains(&label.as_str()))
        .chain(builtin_effect_rows())
        .collect();
    assert_like_node(&rows, ("unsafe", &unsafe_lane));
}

#[test]
fn an_effect_of_a_decoder_live_code_calls_is_kept_in_both_lanes() {
    assert_like_node(&live_call_rows(), ("default", &default_lane));
    let rows: Vec<(String, String)> = live_call_rows()
        .into_iter()
        .filter(|(label, _)| !NEEDS_THE_BUILT_IN_PREMISE.contains(&label.as_str()))
        .collect();
    assert_like_node(&rows, ("unsafe", &unsafe_lane));
}

#[test]
fn a_rotator_that_never_ends_is_removed_under_unsafe() {
    let (label, source) = &endless_rows()[0];
    let code = unsafe_lane(source);
    assert!(!keeps_the_rotator(&code), "{label}: {code}");
}

#[test]
fn ordinary_machinery_no_call_uses_is_still_removed_under_unsafe() {
    let kept: Vec<&str> = ordinary_rows()
        .into_iter()
        .filter(|(_, source)| keeps_the_rotator(&unsafe_lane(source)))
        .map(|(label, _)| label)
        .collect();
    assert!(kept.is_empty(), "{kept:?}");
}

#[test]
fn a_rotator_that_never_ends_is_kept() {
    let lost: Vec<&str> = endless_rows()
        .into_iter()
        .filter(|(_, source)| !keeps_the_rotator(&default_lane(source)))
        .map(|(label, _)| label)
        .collect();
    assert!(lost.is_empty(), "{lost:?}");
}

#[test]
fn a_kept_rotator_is_named_in_a_note() {
    for source in [format!("{}{END}", unit(LOG)), endless_rows()[0].1.clone()] {
        let out = Pipeline::new(Options::default()).run(&source);
        let noted = out
            .notes
            .iter()
            .any(|note| note.message == untwist_deobfuscate::notes::ROTATION_NOT_QUIET);
        assert!(noted, "{:?}", out.notes);
    }
}

#[test]
fn ordinary_machinery_no_call_uses_is_still_removed() {
    let kept: Vec<(&str, String)> = ordinary_rows()
        .into_iter()
        .map(|(label, source)| (label, default_lane(&source)))
        .filter(|(_, code)| keeps_the_rotator(code))
        .collect();
    assert!(kept.is_empty(), "{kept:#?}");
}

#[test]
fn a_built_in_another_script_replaces_keeps_the_rotator() {
    let patch = "parseInt=function(x){console.log('pi',x);return +x[0];};\n";
    let source = format!("{}{END}", unit(""));
    let codes = Pipeline::new(Options::default())
        .run_many(&[patch, source.as_str()])
        .codes;
    assert!(keeps_the_rotator(&codes[1]), "{}", codes[1]);
}

#[test]
fn a_rotator_freed_of_a_nested_protection_still_leaves_with_the_protection_beside_it() {
    assert_eq!(
        default_lane(BESIDE_A_PROTECTION).trim(),
        "console.log(\"\");"
    );
}

#[test]
fn an_effect_after_the_evaluator_stops_is_kept_in_both_lanes() {
    let rows = late_rows();
    assert_like_node(&rows, ("default", &default_lane));
    assert_like_node(&rows, ("unsafe", &unsafe_lane));
}

#[test]
fn a_getter_read_after_the_evaluator_stops_is_kept_in_both_lanes() {
    let getter =
        "Object.defineProperty(globalThis,'zed',{get(){console.log('read');return 1;}});\n";
    let rows = [(
        "a read of an unbound name".to_string(),
        format!("{getter}{}{END}", late("if(b==105001)zed;")),
    )];
    assert_like_node(&rows, ("default", &default_lane));
    assert_like_node(&rows, ("unsafe", &unsafe_lane));
}

#[test]
fn an_effect_behind_a_test_of_an_outer_name_is_kept_under_unsafe() {
    let rows = [
        (
            "counter".to_string(),
            format!(
                "var hits=0;\n{}console.log('end',hits);\n",
                unit("if(typeof hits!='undefined')hits++;")
            ),
        ),
        (
            "log".to_string(),
            format!(
                "{}{END}",
                unit("if(typeof console!='undefined')console.log('in decoder');")
            ),
        ),
    ];
    assert_like_node(&rows, ("unsafe", &unsafe_lane));
}

#[test]
fn a_built_in_replaced_inside_a_with_statement_keeps_the_rotator() {
    let turned = unit("").replace("'2x','8y','zz'", "'8y','zz','2x'");
    let shift = "shift=function(){console.log('shift');return s.call(this);};";
    let writes = [
        format!("with(Array.prototype){{{shift}}}"),
        format!("with(Array.prototype){{var {shift}}}"),
        format!("with([].__proto__)with({{}}){{var {shift}}}"),
        format!("with(Array)prototype.{shift}"),
        format!("with([])constructor.prototype.{shift}"),
        format!(
            "with([])__proto__['sh'+'ift']={}",
            shift.trim_start_matches("shift=")
        ),
    ];
    let rows: Vec<(String, String)> = writes
        .into_iter()
        .flat_map(|write| {
            let before = format!("var s=Array.prototype.shift;{write}\n");
            [
                (
                    format!("in a function: {write}"),
                    format!("{before}(function(){{{turned}{END}}})();\n"),
                ),
                (
                    format!("top level: {write}"),
                    format!("{before}{turned}{END}"),
                ),
            ]
        })
        .collect();
    assert_like_node(&rows, ("default", &default_lane));
}

#[test]
fn a_built_in_another_script_replaces_keeps_a_rotator_with_private_names() {
    let wrapped = format!("(function(){{{}{END}}})();\n", unit(""));
    let module = format!("import x from 'node:fs';\n{}{END}", unit(""));
    let second = |first: &str, source: &str| {
        Pipeline::new(Options::default())
            .run_many(&[first, source])
            .codes[1]
            .clone()
    };
    let patches = [
        "var s=Array.prototype.shift;Array.prototype.shift=function(){console.log('shift');return s.call(this);};\n",
        "var k='sh'+'ift',s=Array.prototype[k];Array.prototype[k]=function(){console.log('shift');return s.call(this);};\n",
        "parseInt=function(x){console.log('pi',x);return +x[0];};\n",
        "var o={shift:1};o.shift=2;\n",
    ];
    for source in [&wrapped, &module] {
        let free = second("console.log('other');\n", source);
        assert!(!keeps_the_rotator(&free), "{free}");
        for patch in patches {
            let code = second(patch, source);
            assert!(keeps_the_rotator(&code), "{patch}{code}");
        }
    }
}

#[test]
fn a_decoder_with_an_effect_the_rotator_never_calls_keeps_the_unit_in_both_lanes() {
    let source = format!(
        "var hits=0;\n{}function M(a,b){{hits++;a=a-0;var c=A();var d=c[a];return d;}}\n{END}",
        unit("")
    );
    for (lane, code) in [
        ("default", default_lane(&source)),
        ("unsafe", unsafe_lane(&source)),
    ] {
        assert!(keeps_the_rotator(&code), "{lane}: {code}");
    }
}
