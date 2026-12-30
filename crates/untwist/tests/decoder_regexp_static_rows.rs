use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{self, node_or_skip};

const ROTATOR: &str = "(function(a,b){var c=L,d=a();while(!![]){try{var e=parseInt(c(0))/1+parseInt(c(1))/2;if(e===b)break;else d['push'](d['shift']());}catch(f){d['push'](d['shift']());}}}(A,6));\n";
const ARRAY: &str = "function A(){var u=['2x','8y','zz'];A=function(){return u;};return A();}\n";
const CALL: &str = "console.log(L(2));\n";
const REPLACES: &str = "d=d.replace(/([a-z])$/,'$1');";
const READ: &str = "console.log('end',RegExp.$1);\n";

const HIDDEN_READS: [&str; 26] = [
    "console.log('end',RegExp.valueOf().$1);\n",
    "console.log('end',RegExp.valueOf().lastMatch);\n",
    "var k=['constructor'][0    "console.log('end',RegExp.valueOf()[(function $1(){}).name]);\n",
    "console.log('end',RegExp.valueOf()[(class lastMatch{}).name]);\n",
    "console.log('end',RegExp.valueOf()[/lastMatch/.source]);\n",
    "class C{static #lastMatch=1;static g(o){try{return o.#lastMatch;}catch(e){return e.message.split('#')[1].split(' ')[0];}}}console.log('end',RegExp.valueOf()[C.g({})]);\n",
    "console.log('end',RegExp.valueOf()[(class $1{static n(){return this.name;}}).n()]);\n",
    "console.log('end',RegExp.valueOf()[(''+/$1/).slice(1,-1)]);\n",
];console.log('end',/x/[k].$1);\n",
    "console.log('end',RegExp['valueOf']()['$1']);\n",
    "console.log('end',/x/.constructor.valueOf().$1);\n",
    "RegExp.g=function(){return this.$1;};console.log('end',RegExp.g());\n",
    "console.log('end',RegExp.__lookupGetter__('$1')());\n",
    "function g(R){return R.lastMatch;}console.log('end',g(RegExp.valueOf()));\n",
    "console.log('end',RegExp.valueOf().valueOf().$1);\n",
    "var k=[11].map(function(){return 'constructor';})[0];console.log('end',/x/[k].lastMatch);\n",
    "var k=['constructor'][0];console.log('end',new RegExp('q')[k].$1);\n",
    "var k=['constructor'][0];var o={c:/x/};console.log('end',o.c[k].$1);\n",
    "var x=/x/;var k=['constructor'][0];console.log('end',x[k].$1);\n",
    "var k=['__proto__'][0],c=['constructor'][0];console.log('end',/x/[k][c].$1);\n",
    "var c='constr';c+='uctor';console.log('end',/x/[c].$1);\n",
    "var c=process.argv.length>99?1:2;var m={1:'x',2:'constructor'};console.log('end',/x/[m[c]].$1);\n",
    "var R=(RegExp&&0)||RegExp.valueOf();console.log('end',R.$1);\n",
    "var R;RegExp.valueOf();R=RegExp.valueOf();console.log('end',R['$1']);\n",
    "var R=(RegExp.valueOf(),RegExp.valueOf());console.log('end',R.lastMatch);\n",
    "var R=[!RegExp,RegExp.valueOf()][1];console.log('end',R.lastMatch);\n",
];

fn decoder(work: &str) -> String {
    format!("{ROTATOR}function L(a,b){{a=a-0;var c=A();var d=c[a];{work}return d;}}\n{ARRAY}")
}

fn called(work: &str, rest: &str) -> String {
    format!("{}{CALL}{rest}", decoder(work))
}

fn caching(effect: &str) -> String {
    format!("{ROTATOR}function L(a,b){{var c=A();L=function(a,b){{a=a-0;var d=c[a];if(L.init===undefined){{var f=function(s){{return s+'';}};L.dec=f;L.memo={{}};L.init=!![];}}var k=c[0];var h=a+k;var g=L.memo[h];if(!g){{if(d=='qq'&&a==1){{{effect}}}d=L.dec(d);L.memo[h]=d;}}else{{d=g;}}return d;}};return L(a,b);}}\nfunction A(){{var u=['zz','qq','ww','2x','8y'];A=function(){{return u;}};return A();}}\nconsole.log(L(2),L(4));\n")
}

fn reads() -> Vec<(&'static str, String)> {
    [
        ("first group", READ),
        ("last match", "console.log('end',RegExp.lastMatch);\n"),
        ("input", "console.log('end',RegExp['$_']);\n"),
        ("alias", "var Q=RegExp;console.log('end',Q.$1);\n"),
        ("destructured", "var {$1:q}=RegExp;console.log('end',q);\n"),
        ("joined key", "var k='$'+'1';console.log('end',RegExp[k]);\n"),
        (
            "unknown key",
            "function g(k){return RegExp[k];}\nconsole.log('end',g(process.argv.length?'$1':''));\n",
        ),
        (
            "constructor of a regex",
            "console.log('end',/x/.constructor.$1);\n",
        ),
        (
            "global object",
            "console.log('end',globalThis['RegExp'].$1);\n",
        ),
        ("code text", "console.log('end',eval('RegExp.$1'));\n"),
        (
            "Reflect.get",
            "console.log('end',Reflect.get(RegExp,'$1'));\n",
        ),
    ]
    .map(|(label, read)| (label, called(REPLACES, read)))
    .into()
}

fn hidden_reads() -> Vec<(&'static str, String)> {
    let named_by_the_array = decoder(REPLACES).replace("'zz'", "'zz','$1','valueOf'")
        + CALL
        + "console.log('end',RegExp[L(4)]()[L(3)]);\n";
    HIDDEN_READS
        .iter()
        .map(|read| (*read, called(REPLACES, read)))
        .chain([("names from the string array", named_by_the_array)])
        .flat_map(|(label, source)| {
            let enclosed = format!("(function(){{\n{source}}})();\n");
            [(label, source), (label, enclosed)]
        })
        .collect()
}

fn some_throw() -> String {
    let decoder = decoder(&format!("if(a>5)throw 1;{REPLACES}"));
    format!("(function(){{\n{decoder}var s=[];try{{s.push(L(1));s.push(L(8));}}catch(e){{s.push('c');}}s.push(L(2));console.log(s.join());\nconsole.log('end',RegExp.$1,RegExp.lastMatch);\n}})();\n")
}

fn runs() -> Vec<(&'static str, String)> {
    let last = "console.log('end',RegExp.lastMatch);\n";
    let mut rows = [
        ("search with a text", "d.search('z');"),
        ("search by a joined key", "d['sea'+'rch']('z');"),
        ("a key in a local", "var k='match';d[k]('z');"),
        ("a made regex", "new RegExp('z').test(d);"),
        ("test", "/z/.test(d);"),
        ("split by a regex", "d.split(/z/);"),
    ]
    .map(|(label, work)| (label, called(work, last)))
    .to_vec();
    rows.extend([
        ("a call that throws beside decoded ones", some_throw()),
        (
            "only the rotator calls it",
            format!("{}{READ}", decoder(REPLACES)),
        ),
        (
            "a skipped call replaces",
            caching("'zq'.replace(/z(q)/,'');") + READ,
        ),
        (
            "a skipped call tests",
            caching("/a/g.test('a');") + "console.log('end',RegExp.$_);\n",
        ),
        (
            "a skipped call tests a group",
            caching("/(a)/.test('a');") + READ,
        ),
    ]);
    rows
}

fn decoded_sources() -> [String; 5] {
    [
        called(REPLACES, "console.log(/x(y)/.test('xy'));\n"),
        called(REPLACES, "console.log(RegExp('x').source);\n"),
        called(REPLACES, "var o={$1:1};console.log(o.$1);\n"),
        called("", READ),
        called("d=d.split('').join('');", READ),
    ]
}

fn lane(unsafe_transforms: bool, source: &str) -> String {
    let options = Options {
        unsafe_transforms,
        ..Options::default()
    };
    Pipeline::new(options).run(source).code().to_string()
}

fn assert_like_node(rows: Vec<(&'static str, String)>) {
    let Some(node) = node_or_skip() else {
        return;
    };
    let rows: Vec<(String, String)> = rows
        .into_iter()
        .map(|(label, source)| (label.to_string(), source))
        .collect();
    let by_default = |source: &str| lane(false, source);
    let wrong = node_rows::mismatches(&node, &rows, &[("default", &by_default)]);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_read_of_the_regexp_statics_sees_the_regex_of_the_decoder() {
    assert_like_node(reads());
}

#[test]
fn a_read_on_a_hidden_regexp_is_seen_when_the_name_is_written_out() {
    assert_like_node(hidden_reads());
}

#[test]
fn every_way_a_decoder_runs_a_regex_is_seen_by_a_later_read() {
    assert_like_node(runs());
}

#[test]
fn a_program_that_does_not_read_the_statics_of_a_regex_the_decoder_ran_is_decoded() {
    for source in decoded_sources() {
        for unsafe_transforms in [false, true] {
            let code = lane(unsafe_transforms, &source);
            assert!(!code.contains("shift"), "{source}\n{code}");
        }
    }
}

fn first_of_two(unsafe_transforms: bool, other: &str) -> String {
    let options = Options {
        unsafe_transforms,
        ..Options::default()
    };
    let decoding = called(REPLACES, "");
    Pipeline::new(options)
        .run_many(&[decoding.as_str(), other])
        .codes[0]
        .clone()
}

#[test]
fn a_read_in_another_input_keeps_the_decoder() {
    for unsafe_transforms in [false, true] {
        let free = first_of_two(unsafe_transforms, "console.log(/x(y)/.test('xy'));\n");
        assert!(!free.contains("shift"), "{free}");
    }
    for read in [
        READ,
        "var Q=RegExp;console.log(Q.$1);\n",
        "console.log(/x/.constructor['$'+'1']);\n",
    ] {
        let code = first_of_two(false, read);
        assert!(
            code.contains("shift") && code.contains("L(2)"),
            "{read}{code}"
        );
    }
}

#[test]
fn under_unsafe_no_code_is_assumed_to_read_what_a_decoder_matched() {
    for (label, source) in reads() {
        let code = lane(true, &source);
        assert!(!code.contains("shift"), "{label}\n{code}");
    }
    let code = first_of_two(true, READ);
    assert!(!code.contains("shift"), "{code}");
}
