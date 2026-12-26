use std::path::Path;

use oxc_allocator::Allocator;
use untwist::{Options, Pipeline, Plugins, Stage};
use untwist_core::pass::{Cx, Pass};
use untwist_testing::node_rows::{node_or_skip, printed_as_commonjs};

const LAYERED: [&str; 10] = [
    "n2-s101", "n2-s103", "n2-s112", "n2-s119", "n2-s122", "n3-s101", "n3-s109", "n3-s112",
    "n3-s119", "n3-s129",
];

const DECODED_UNDER_UNSAFE: [&str; 3] = ["n3-s112", "n3-s119", "n3-s122"];

const TERSER: &str = include_str!("data/printed_line_tests/terser.js");

const CHECKED: &str = r#"var D=function(n){if(D['done']===undefined){const X=function(v){console.log('made');this['a']=v;this['b']=[0x1,0x0,0x0];this['c']=function(){return'newState'};this['d']='\x5cw+\x20*\x5c(\x5c)\x20*{\x5cw+\x20*';this['e']='[\x27|\x22].+[\x27|\x22]\x3b?\x20*}';};X['prototype']['m']=function(){const r=new RegExp(this['d']+this['e']);const s=r['test'](this['c']['toString']())?--this['b'][0x1]:--this['b'][0x0];return this['n'](s);};X['prototype']['n']=function(v){if(!Boolean(~v)){return v;}return this['o'](this['a']);};X['prototype']['o']=function(v){for(let i=0x0,l=this['b']['length'];i<l;i++){this['b']['push'](Math['round'](Math['random']()));l=this['b']['length'];}return v(this['b'][0x0]);};if((''+function(){return 0x0;})['indexOf']('\x0a')===-0x1){new X(D)['m']();}D['done']=!![];}return n;};console.log(D(0x5));"#;

const ACROSS_LINES: &str = "if ((\"\" + function () {\n  return 0;\n}).indexOf(\"\\n\") === -1) {\n  console.log(\"one line\");\n} else {\n  console.log(\"several lines\");\n}\n";

const SELF_READING_HELPER: &str = "var F=function(s){const A='abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789+/=';let a='',b='';const c=a+F,z=(''+function(){return 0x0;})['indexOf']('\\x0a')!==-0x1;for(let q=0x0,t,n,i=0x0;n=s['charAt'](i++);~n&&(t=q%0x4?t*0x40+n:n,q++%0x4)?a+=z||c['charCodeAt'](i+0xa)-0xa!==0x0?String['fromCharCode'](0xff&t>>(-0x2*q&0x6)):q:0x0){n=A['indexOf'](n)}return a};console.log(F('aGVsbG8gd29ybGQ='));";

const BUNDLED: &str = "!(function(e){var a={};function n(t){if(a[t])return a[t].exports;var r=(a[t]={exports:{}});return e[t].call(r.exports,r,r.exports,n),r.exports}return n((n.s=0))})([function(e,t,i){const lib=i(1);console.log(lib)},function(e,t,i){MODULE;e.exports=5}]);";

fn lane(options: Options) -> impl Fn(&str) -> String {
    move |source| {
        Pipeline::new(options.clone())
            .run(source)
            .code()
            .to_string()
    }
}

type Lane = (&'static str, Box<dyn Fn(&str) -> String>);

fn lanes() -> Vec<Lane> {
    let modern = Options {
        modern: untwist::parse_modern_baseline("es2022").ok(),
        ..Options::default()
    };
    assert!(modern.modern.is_some());
    let undecoded = Options {
        deobfuscate: false,
        ..Options::default()
    };
    let unsafe_transforms = Options {
        unsafe_transforms: true,
        ..Options::default()
    };
    vec![
        ("unsafe", Box::new(lane(unsafe_transforms))),
        ("default", Box::new(lane(Options::default()))),
        ("modern", Box::new(lane(modern))),
        ("no-deobfuscate", Box::new(lane(undecoded))),
    ]
}

fn without_the_unsafe_lane() -> Vec<Lane> {
    let lanes = lanes().into_iter();
    lanes.filter(|(name, _)| *name != "unsafe").collect()
}

fn wrong_in_any_lane(node: &Path, name: &str, source: &str) -> Vec<String> {
    wrong_in(node, name, source, lanes())
}

fn wrong_in(node: &Path, name: &str, source: &str, lanes: Vec<Lane>) -> Vec<String> {
    let dir = tempfile::tempdir().unwrap();
    let wanted = printed_as_commonjs(node, dir.path(), source);
    assert!(wanted.is_ok(), "{name}: {wanted:?}");
    lanes
        .into_iter()
        .filter_map(|(lane, transform)| {
            let once = transform(source);
            let twice = transform(&once);
            let got = [&once, &twice].map(|code| printed_as_commonjs(node, dir.path(), code));
            let same = got.iter().all(|got| *got == wanted);
            (!same).then(|| format!("{name} {lane}: want {wanted:?} got {got:?}"))
        })
        .collect()
}

fn layered(name: &str) -> String {
    let path = format!(
        "{}/tests/data/printed_line_tests/{name}.js",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::read_to_string(path).unwrap()
}

fn under_unsafe(source: &str) -> String {
    lane(Options {
        unsafe_transforms: true,
        ..Options::default()
    })(source)
}

#[test]
fn a_layered_program_whose_checker_tests_for_a_line_break_prints_like_its_input() {
    let Some(node) = node_or_skip() else { return };
    let wrong: Vec<String> = LAYERED
        .iter()
        .flat_map(|name| {
            let lanes = without_the_unsafe_lane();
            wrong_in(&node, name, &layered(name), lanes)
        })
        .collect();
    assert_eq!(wrong, Vec::<String>::new());
}

#[test]
fn a_layered_program_with_silenced_consoles_prints_its_source_lines_under_unsafe() {
    let Some(node) = node_or_skip() else { return };
    let dir = tempfile::tempdir().unwrap();
    let wanted = printed_as_commonjs(&node, dir.path(), &layered("source")).unwrap();
    assert!(wanted.contains("settings 1 of 2"), "{wanted}");
    for name in DECODED_UNDER_UNSAFE {
        let output = under_unsafe(&layered(name));
        assert!(!output.contains("while (true)"), "{name}: {output}");
        assert!(!output.contains("newState"), "{name}: {output}");
        let printed = printed_as_commonjs(&node, dir.path(), &output);
        assert_eq!(printed.as_deref(), Ok(wanted.as_str()), "{name}");
    }
}

#[test]
fn a_check_minified_by_terser_still_runs() {
    let Some(node) = node_or_skip() else { return };
    let wrong = wrong_in_any_lane(&node, "terser", TERSER);
    assert_eq!(wrong, Vec::<String>::new());
}

fn with_a_bounded_failure(source: &str) -> String {
    let start = source.find("for(let i=0x0").unwrap();
    let end = source[start..].find("};if(").unwrap() + start;
    format!(
        "{}console.log('bad');return 0x0;{}",
        &source[..start],
        &source[end..]
    )
}

#[test]
fn control_a_check_with_a_regex_of_its_own_prints_like_its_input() {
    let Some(node) = node_or_skip() else { return };
    let head = "'\\x5cw+\\x20*\\x5c(\\x5c)\\x20*{\\x5cw+\\x20*'";
    let tail = "'[\\x27|\\x22].+[\\x27|\\x22]\\x3b?\\x20*}'";
    let source = with_a_bounded_failure(CHECKED).replace("console.log('made');", "");
    assert_eq!(
        (source.matches(head).count(), source.matches(tail).count()),
        (1, 1)
    );
    let source = source
        .replace(head, "'function\\x5c(\\x5c)\\x5c{return\\x27'")
        .replace(tail, "'newState\\x27\\x5c}'");
    let wrong = wrong_in_any_lane(&node, "own regex", &source);
    assert_eq!(wrong, Vec::<String>::new());
}

#[test]
fn a_word_function_that_fails_the_check_in_the_input_passes_it_in_the_output() {
    let Some(node) = node_or_skip() else { return };
    let source = with_a_bounded_failure(CHECKED).replace(
        "function(){return'newState'}",
        "function () { return 'newState'; }",
    );
    let dir = tempfile::tempdir().unwrap();
    let printed = |code: &str| printed_as_commonjs(&node, dir.path(), code);
    assert_eq!(printed(&source), Ok("made\nbad\n5\nexit 0\n".to_string()));
    for (lane, transform) in lanes() {
        assert_eq!(
            printed(&transform(&source)),
            Ok("made\n5\nexit 0\n".to_string()),
            "{lane}"
        );
    }
}

#[test]
fn a_check_behind_a_line_break_test_still_runs() {
    let Some(node) = node_or_skip() else { return };
    let wrong = wrong_in_any_lane(&node, "checked", CHECKED);
    assert_eq!(wrong, Vec::<String>::new());
}

#[test]
fn control_a_test_the_input_holds_across_lines_still_answers_several_lines() {
    let Some(node) = node_or_skip() else { return };
    let wrong = wrong_in_any_lane(&node, "across", ACROSS_LINES);
    assert_eq!(wrong, Vec::<String>::new());
}

#[test]
fn control_a_base64_helper_that_reads_its_own_text_does_not_hang() {
    let Some(node) = node_or_skip() else { return };
    let wrong = wrong_in_any_lane(&node, "helper", SELF_READING_HELPER);
    assert_eq!(wrong, Vec::<String>::new());
}

fn tested_in_a_module(function: &str) -> String {
    let module = CHECKED.replace("function(){return 0x0;}", function);
    let source = BUNDLED.replace("MODULE", &module);
    let options = Options {
        unsafe_transforms: true,
        ..Options::default()
    };
    let output = Pipeline::new(options).run(&source);
    let bundle = output.bundle.expect("a bundle");
    bundle
        .modules
        .iter()
        .map(|module| module.code.as_str())
        .find(|code| code.contains("indexOf"))
        .expect("the module")
        .to_string()
}

#[test]
fn an_unpacked_module_keeps_its_line_break_test_as_the_input_held_it() {
    let one_line = "\"\" + function () {return 0;})";
    let joined = tested_in_a_module("function(){return 0}");
    assert!(joined.contains(one_line), "{joined}");
    let across = tested_in_a_module("function(){\nreturn 0}");
    assert!(!across.contains(one_line), "{across}");
}

const OWN_TEXTS: [&str; 8] = [
    "c=String(F)",
    "c=F.toString()",
    "c=`${a}${F}`",
    "c=a.concat(F)",
    "c=[a,F].join('')",
    "c=a+(0,F)",
    "G=F,c=a+G",
    "c=a+arguments.callee",
];

const CHARACTER_READS: [&str; 4] = [
    "c.codePointAt(i+0xa)-0xa!==0x0",
    "c[i+0xa]!=='\\n'",
    "c.at(i+0xa)!=='\\n'",
    "c.substr(i+0xa,1)!=='\\n'",
];

const WRONG_TEXT: &str = "var F=function(s){var c=String(F),z=(\"\"+function(){return 0;}).indexOf(\"\\n\")!==-1;return z||c[14]!==\"\\n\"?s:\"?\"};console.log(F(\"ok\"));";

const TEST_OUTSIDE: &str = "var ok=(\"\"+function(){return 0;}).indexOf(\"\\n\")===-1;var F=function(s){var c=String(F);return !ok||c[14]!==\"\\n\"?s:\"?\"};console.log(F(\"ok\"));";

const READ_OUTSIDE: &str = "var ok=(\"\"+function(){return 0;}).indexOf(\"\\n\")===-1;var F=function(s){var t=s;return t;};var c=String(F);console.log(!ok||c.indexOf(\"\\n\")===-1?\"ok\":\"?\");";

const TEXT_PASSED: &str = "var ok=(\"\"+function(){return 0;}).indexOf(\"\\n\")===-1;var F=function(s){var t=s;return t;};var text=function(f){return String(f);};var c=text(F);console.log(!ok||c.indexOf(\"\\n\")===-1?\"ok\":\"?\");";

const HANGS: &str = "var F=function(s){var c=String(F),z=(\"\"+function(){return 0;}).indexOf(\"\\n\")!==-1;while(!z&&c[14]===\"\\n\"){}return s};console.log(F(\"ok\"));";

#[test]
fn control_a_function_that_reads_its_own_text_in_another_way_prints_like_its_input() {
    let Some(node) = node_or_skip() else { return };
    let helpers = OWN_TEXTS.iter().flat_map(|own| {
        CHARACTER_READS.map(|read| {
            let helper = SELF_READING_HELPER.replace("c=a+F", own);
            let source = helper.replace("c['charCodeAt'](i+0xa)-0xa!==0x0", read);
            (format!("{own} {read}"), source)
        })
    });
    let small = [
        ("wrong text", WRONG_TEXT),
        ("hang", HANGS),
        ("test outside", TEST_OUTSIDE),
        ("text read outside", READ_OUTSIDE),
        ("text passed", TEXT_PASSED),
    ];
    let wrong: Vec<String> = helpers
        .chain(small.map(|(name, source)| (name.to_string(), source.to_string())))
        .flat_map(|(name, source)| wrong_in_any_lane(&node, &name, &source))
        .collect();
    assert_eq!(wrong, Vec::<String>::new());
}

#[test]
fn a_check_whose_texts_stay_encoded_still_runs() {
    let Some(node) = node_or_skip() else { return };
    let encoded = CHECKED
        .replace("return'newState'", "return'ne'+k('wSta','q')+'te'")
        .replace("this['e']='", "this['e']=k('q','q')+'");
    let source =
        format!("function k(t,s){{return t.split(s).join(process.argv0?'':'x');}}{encoded}");
    assert_eq!(source.matches("k('").count(), 2);
    let quiet = source.replace("console.log('made');", "");
    for (name, source) in [("encoded texts", source), ("no layer", quiet)] {
        let wrong = wrong_in_any_lane(&node, name, &source);
        assert_eq!(wrong, Vec::<String>::new());
    }
}

#[test]
fn an_input_with_other_line_ends_prints_like_it() {
    let Some(node) = node_or_skip() else { return };
    for ends in ["\r\n", "\r"] {
        let source = CHECKED.replace(';', &format!(";{ends}"));
        let source = source.replace(&format!("0x0;{ends}}}"), "0x0;}");
        let wrong = wrong_in_any_lane(&node, &format!("{ends:?}"), &source);
        assert_eq!(wrong, Vec::<String>::new());
    }
}

struct Failing;

impl<'a> Pass<'a> for Failing {
    fn name(&self) -> &'static str {
        "failing"
    }

    fn enter_program(&mut self, _: &mut oxc_ast::ast::Program<'a>, _: &mut Cx<'a, '_>) {
        panic!("a plugin that fails");
    }
}

fn failing(_: &Allocator) -> Box<dyn Pass<'_> + '_> {
    Box::new(Failing)
}

#[test]
fn a_check_behind_a_line_break_test_still_runs_in_what_a_panic_leaves() {
    let Some(node) = node_or_skip() else { return };
    let mut plugins = Plugins::new();
    plugins.register(Stage::AfterDeobfuscate, failing);
    let options = Options {
        plugins,
        ..Options::default()
    };
    let output = Pipeline::new(options).run(CHECKED);
    assert_eq!(output.panicked, [0]);
    let dir = tempfile::tempdir().unwrap();
    let wanted = printed_as_commonjs(&node, dir.path(), CHECKED);
    assert_eq!(
        printed_as_commonjs(&node, dir.path(), output.code()),
        wanted
    );
}
