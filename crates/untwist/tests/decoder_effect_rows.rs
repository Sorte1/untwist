#[path = "common/decoder_effects.rs"]
mod decoder_effects;

use std::sync::mpsc::channel;
use std::thread;
use std::time::Duration;

use decoder_effects::{
    builtin_effect_rows, caching_decoder, default_lane, effect_rows, endless_rows,
    keeps_the_rotator, plain_decoder, second_unit, skipped_miss_rows, skipped_term_rows,
    skipped_write_only_memo_rows, unit, unsafe_lane, write_only_memo_decoder, ARRAY, END, LOG,
    NEEDS_THE_BUILT_IN_PREMISE, ROTATOR, SKIPPED_ARRAY,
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

#[test]
fn an_effect_in_a_checksum_term_the_search_skips_is_kept_in_both_lanes() {
    for rows in [
        skipped_term_rows(),
        skipped_miss_rows(),
        skipped_write_only_memo_rows(),
    ] {
        assert_like_node(&rows, ("default", &default_lane));
        assert_like_node(&rows, ("unsafe", &unsafe_lane));
    }
}

fn skipped_endless_source() -> String {
    format!(
        "{ROTATOR}{}{SKIPPED_ARRAY}console.log(L(2),L(4));\n",
        plain_decoder("for(;;){}")
    )
}

fn quiet_skipped_sources() -> [String; 6] {
    let calls = "console.log(L(2),L(4));\n";
    let rotator = ROTATOR.replace("d=a()", "d=a");
    let direct = ROTATOR
        .replace("var c=L,d=a();", "")
        .replace("c(", "L(")
        .replace("d[", "a[");
    let list = "const A=['zz','qq','ww','2x','8y'];\n";
    let decoder = "function(c,d){c=c-0;var g=A[c];return g;}";
    [
        format!("{ROTATOR}{}{SKIPPED_ARRAY}{calls}", plain_decoder("")),
        format!("{ROTATOR}{}{SKIPPED_ARRAY}{calls}", caching_decoder("")),
        format!("{list}{rotator}function L(a,b){{return L={decoder},L(a,b);}}\n{calls}"),
        format!("{list}const L={decoder};\n{rotator}{calls}"),
        format!("{list}{direct}function L(a,b){{return L={decoder},L(a,b);}}\n{calls}"),
        format!("{list}const L={decoder};\n{direct}{calls}"),
    ]
}

const ENDING_LOOPS: [(&str, &str); 4] = [
    ("for(var i=0;i<5;i++){", ""),
    ("for(var i=0;i<d.length;i++){", "d.charCodeAt(i);"),
    ("for(var i=0,n=d.length;i<n;i++){", "d.charCodeAt(i);"),
    ("for(var i=0,e;e=d.charAt(i++);){", ""),
];

fn skipped_loop_source(effect: &str) -> String {
    format!(
        "{ROTATOR}{}{SKIPPED_ARRAY}console.log(L(2),L(4));\n",
        caching_decoder(effect)
    )
}

#[test]
fn a_caching_decoder_with_a_loop_that_ends_in_a_skipped_call_is_decoded() {
    for (head, body) in ENDING_LOOPS {
        let source = skipped_loop_source(&format!("{head}{body}}}"));
        for code in [default_lane(&source), unsafe_lane(&source)] {
            assert_eq!(code.trim(), "console.log(\"zz\", \"ww\");", "{source}");
        }
    }
}

const LOOPS_WITH_A_HIDDEN_WRITE: [&str; 14] = [
    "for(var i=0,j=(i=-1/0);i<9;i++){}",
    "for(var i=0,n=9,k=(n=1/0);i<n;i++){}",
    "for(var i=0,j=[i=-1/0];i<9;i++){}",
    "for(var i=0,j=[i=-1/0][0];i<9;i++){}",
    "var i;var z=function(){{let i;}i=0;};for(i=0;i<9;i++){z();}",
    "var i;var z=function(){try{throw 1}catch(i){}i=0;};for(i=0;i<9;i++){z();}",
    "var i;var z=function(){for(let i=0;i<1;i++){}i=0;};for(i=0;i<9;i++){z();}",
    "var i;var z=function(){{const i=5;}i=0;};for(i=0;i<9;i++){z();}",
    "var i;function z(){{let i;}i=0;}for(i=0;i<9;i++){z();}",
    "var i,n;var z=function(){{let n;}n++;};for(i=0,n=9;i<n;i++){z();}",
    "var t=['a'];t.charAt=function(){return 'a';};for(var i=0,x;x=t.charAt(i++);){}",
    "var t=function(){};t.charAt=function(){return 'a';};for(var i=0,x;x=t.charAt(i++);){}",
    "var t=['a'];var z=function(){t.charAt=function(){return 'a';};};z();for(var i=0,x;x=t.charAt(i++);){}",
    "var t=['a'];t.charAt=function(){return 'a';};var z=function(){t.length=t.length+1;};for(var i=0;i<t.length;i++){t.charAt(i);z();}",
];

const FAKE_TEXT: &str = "var q=['a'];q.charAt=function(){return 'a';};";
const READS_ITS_PARAMETER: &str =
    "var z=function(t){for(var i=0,x;x=t.charAt(i++);){}return t+'';};";

const HELPERS_GIVEN_NO_TEXT: [&str; 15] = [
    "z(q);",
    "z('a');z(q);",
    "z(...[q]);",
    "z.call(0,q);",
    "z.apply(0,[q]);",
    "z.bind(0,q)();",
    "var y=z;y(q);",
    "new z(q);",
    "[q].map(z);",
    "var y=function(t){t=q;for(var i=0,x;x=t.charAt(i++);){}};y('a');",
    "var y=function(){if(a==1){return q;}return 'a';};z(y());",
    "var t='a';if(a==1){t=q;}z(t);",
    "L.x=z;L.x(q);",
    "L.x=z;var y=L;y.x(q);",
    "L.x=z;L['x'].call(0,q);",
];

const HELPERS_GIVEN_A_TEXT: [&str; 5] = [
    "z('a');",
    "z(d);",
    "z(c[0]);",
    "z(z('a'));",
    "z(decodeURIComponent('a'));",
];

const REPLACED_BUILT_INS: [(&str, &str); 4] = [
    (
        "String.prototype.charAt=function(){return 'a';};",
        "z('a');",
    ),
    (
        "decodeURIComponent=function(){return Q;};",
        "z(decodeURIComponent('a'));",
    ),
    (
        "String.fromCharCode=function(){return Q;};",
        "z(String.fromCharCode(97));",
    ),
    ("String=function(){return Q;};", "z(String('a'));"),
];

#[test]
fn a_loop_over_the_parameter_of_a_helper_ends_only_when_every_call_passes_a_text() {
    for call in HELPERS_GIVEN_NO_TEXT {
        let source = skipped_loop_source(&format!("{FAKE_TEXT}{READS_ITS_PARAMETER}{call}"));
        assert!(keeps_the_rotator(&default_lane(&source)), "{call}");
    }
    for call in HELPERS_GIVEN_A_TEXT {
        let source = skipped_loop_source(&format!("{READS_ITS_PARAMETER}{call}"));
        assert!(!keeps_the_rotator(&default_lane(&source)), "{call}");
    }
}

#[test]
fn a_loop_in_the_helper_a_decoder_keeps_on_itself_ends_only_for_a_text() {
    let looping = |effect: &str| {
        let source = skipped_loop_source(effect);
        let helper = "return s+'';";
        assert!(source.contains(helper));
        source.replace(helper, "for(var i=0,x;x=s.charAt(i++);){}return s+'';")
    };
    assert!(!keeps_the_rotator(&default_lane(&looping(""))));
    for effect in ["d=q;", "L.dec(q);", "var y=L;y.dec(q);", "L['d'+'ec'](q);"] {
        let source = looping(&format!("{FAKE_TEXT}{effect}"));
        assert!(keeps_the_rotator(&default_lane(&source)), "{effect}");
    }
}

#[test]
fn a_loop_over_what_a_replaced_built_in_returns_is_not_said_to_end() {
    for (replaces, call) in REPLACED_BUILT_INS {
        let fake = "var Q=['a'];Q.charAt=function(){return 'a';};";
        let unit = skipped_loop_source(&format!("{READS_ITS_PARAMETER}{call}"));
        let source = format!("{fake}{replaces}\n{unit}");
        assert!(keeps_the_rotator(&default_lane(&source)), "{replaces}");
    }
}

#[test]
fn a_loop_over_an_entry_that_is_no_text_is_not_said_to_end() {
    let calls = "z(c[0]);z(c[1]);z(c[2]);z(c[3]);z(c[4]);z(c[5]);";
    let source = skipped_loop_source(&format!("{READS_ITS_PARAMETER}{calls}"));
    let entry = "'8y',{charAt:function(){return 'a';}}]";
    assert!(!keeps_the_rotator(&default_lane(&source)));
    let source = source.replace("'8y']", entry);
    assert!(source.contains(entry));
    assert!(keeps_the_rotator(&default_lane(&source)));
}

#[test]
fn a_helper_the_program_sets_from_outside_is_not_said_to_end() {
    let unit = skipped_loop_source(&format!("{READS_ITS_PARAMETER}if(!L.x){{L.x=z;}}L.x('a');"));
    let source = format!("L.x=function(){{for(;;){{}}}};\n{unit}");
    assert!(keeps_the_rotator(&default_lane(&source)));
}

#[test]
fn a_caching_decoder_with_an_endless_loop_in_a_skipped_call_is_kept_by_default() {
    let written = ENDING_LOOPS.map(|(head, body)| format!("{head}{body}i=0;}}"));
    let others = [
        "for(;;){}",
        "while(true){}",
        "do{}while(true);",
        "for(var i=0;i<d.length;i++){d+=d.charAt(i);}",
        "var z=function(){i=0;};for(var i=0;i<5;i++){z();}",
    ]
    .map(str::to_string);
    let hidden = LOOPS_WITH_A_HIDDEN_WRITE.map(str::to_string);
    for effect in written.iter().chain(&others).chain(&hidden) {
        let source = skipped_loop_source(effect);
        assert!(keeps_the_rotator(&default_lane(&source)), "{effect}");
        assert!(!keeps_the_rotator(&unsafe_lane(&source)), "{effect}");
    }
}

#[test]
fn a_decoder_whose_skipped_terms_have_no_effect_is_still_decoded() {
    for source in quiet_skipped_sources() {
        for code in [default_lane(&source), unsafe_lane(&source)] {
            assert_eq!(code.trim(), "console.log(\"zz\", \"ww\");", "{source}");
        }
    }
}

#[test]
fn a_decoder_that_writes_a_memo_it_never_reads_is_decoded_under_unsafe() {
    let source = format!(
        "{ROTATOR}{}{SKIPPED_ARRAY}console.log(L(2),L(4));\n",
        write_only_memo_decoder("")
    );
    assert_eq!(unsafe_lane(&source).trim(), "console.log(\"zz\", \"ww\");");
}

#[test]
fn a_skipped_term_that_never_ends_is_kept_by_default_and_assumed_to_end_under_unsafe() {
    let source = skipped_endless_source();
    assert!(keeps_the_rotator(&default_lane(&source)));
    assert!(!keeps_the_rotator(&unsafe_lane(&source)));
}

const LONGEST: Duration = Duration::from_secs(60);
const READS_S: &str = "for(var i=0,x;x=s.charAt(i++);){}";

fn in_time(effect: String) -> [String; 2] {
    let (sender, receiver) = channel();
    let shown = effect.chars().take(200).collect::<String>();
    thread::spawn(move || {
        let source = skipped_loop_source(&effect);
        sender.send([default_lane(&source), unsafe_lane(&source)])
    });
    match receiver.recv_timeout(LONGEST) {
        Ok(codes) => codes,
        Err(error) => panic!("{error}: {shown}"),
    }
}

fn helpers_that_double(length: usize) -> String {
    let links = (1..=length)
        .map(|at| {
            let before = at - 1;
            format!("var z{at}=function(s){{z{before}(s);z{before}(s);}};")
        })
        .collect::<String>();
    format!("var z0=function(s){{{READS_S}}};{links}z{length}('abc');")
}

#[test]
fn a_skipped_call_of_a_helper_that_calls_itself_is_decoded_in_time() {
    for effect in [
        "var z=function(s,n){if(n>0){z(s,n-1);}#};z('abc',2);",
        "var z=function(s){if(a==7){z(s);}#};z('abc');",
        "var y=function(s){if(a==7){z(s);}};var z=function(s){y(s);#};z('abc');",
        "var y=function(n){if(n>0){return y(n-1);}return 'abc';};var z=function(s){#};z(y(2));",
    ] {
        for code in in_time(effect.replace('#', READS_S)) {
            assert!(!keeps_the_rotator(&code), "{effect}\n{code}");
        }
    }
}

#[test]
fn a_skipped_call_of_a_declared_helper_that_calls_itself_is_answered_in_time() {
    let effect = "function z(s){if(a==7){z(s);}#}z('abc');";
    let [by_default, under_unsafe] = in_time(effect.replace('#', READS_S));
    assert!(keeps_the_rotator(&by_default), "{by_default}");
    assert!(!keeps_the_rotator(&under_unsafe), "{under_unsafe}");
}

#[test]
fn a_chain_of_helpers_that_doubles_at_each_step_is_answered_in_time() {
    for code in in_time(helpers_that_double(30)) {
        assert!(!keeps_the_rotator(&code), "{code}");
    }
    in_time(helpers_that_double(2_000));
}

#[test]
fn a_skipped_call_that_goes_on_after_a_pause_is_kept_in_both_lanes() {
    for effect in [
        "var z=async function(){await 0;z();};z();",
        "var q=(async function(){})();var z=function(){q.then(z);};z();",
        "var q=(async()=>{})();var z=function(){q.then(z);};z();",
        "var o={async m(){await 0;o.m();}};o.m();",
        "var z=async()=>{await 0;z();};z();",
        "var z=function*(){yield 0;};z().next();",
    ] {
        for code in in_time(effect.to_string()) {
            assert!(keeps_the_rotator(&code), "{effect}\n{code}");
        }
    }
}
