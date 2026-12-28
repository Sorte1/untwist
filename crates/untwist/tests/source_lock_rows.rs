use untwist::{Options, Pipeline, INTEGRITY_TEXT_CHANGED};
use untwist_testing::js_files_in;
use untwist_testing::node_rows::{self, node_or_skip, Mode};

const HANGING: [&str; 5] = ["strings", "control", "functions", "mixed", "objects"];
const EDITED: [&str; 3] = ["strings", "control", "mixed"];
const HASH_HEAD: &str = r#","g")){"#;

const HASH: &str =
    "function digest(s){var h=7;for(var i=0;i<s.length;i++){h=(h*31+s.charCodeAt(i))|0}return h}\n\
     function check(f){return digest(f.toString())}\n";
const TARGET: &str = "function add(a,b){return a+b}";
const OTHER: &str = "function mul(a,b){return a*b}";
const HANG: &str = "while(true){}";
const UNRELATED_VALUES: usize = 200;

fn digest(text: &str) -> i32 {
    text.encode_utf16().fold(7i32, |hash, unit| {
        hash.wrapping_mul(31).wrapping_add(i32::from(unit))
    })
}

fn run(source: &str, unsafe_transforms: bool) -> (String, bool) {
    let out = Pipeline::new(Options {
        unsafe_transforms,
        ..Options::default()
    })
    .run(source);
    let passed = out
        .notes
        .iter()
        .any(|note| note.message == INTEGRITY_TEXT_CHANGED);
    (out.code().to_string(), passed)
}

fn default_lane(source: &str) -> String {
    run(source, false).0
}

fn unsafe_lane(source: &str) -> String {
    run(source, true).0
}

fn fixture(name: &str) -> String {
    js_files_in("fixtures/js-confuser")
        .into_iter()
        .find(|(found, _)| found.ends_with(&format!("/{name}")))
        .map(|(_, source)| source)
        .unwrap_or_else(|| panic!("{name} is missing"))
}

fn flattened(sample: &str) -> String {
    fixture(&format!("cff+lock-integrity--{sample}-1.js"))
}

fn edited(source: &str) -> String {
    assert_eq!(source.matches(HASH_HEAD).count(), 1);
    source.replacen(HASH_HEAD, &format!("{HASH_HEAD}0;"), 1)
}

fn turned_around(source: &str) -> String {
    let at = source.rfind("){return __p_").expect("a guard");
    let open = source[..at].rfind("if(").expect("a test") + 3;
    let (local, number) = source[open..at].split_once("===").expect("an equality");
    format!("{}{number}==={local}{}", &source[..open], &source[at..])
}

fn hand_written() -> Vec<(String, String)> {
    let number = digest(TARGET);
    let used = "console.log(add(1,2));\n";
    let locks: Vec<(&str, String)> = vec![
        ("if else hang", format!("if(check(add)==={number}){{{used}}}else{{{HANG}}}")),
        ("number first", format!("if({number}!==check(add)){HANG}\n{used}")),
        ("loose", format!("if(check(add)!={number}){HANG}\n{used}")),
        ("through a variable", format!("var h=check(add);\nif(h!=={number}){HANG}\n{used}")),
        ("number in a variable", format!("const n={number};\nif(check(add)!==n){HANG}\n{used}")),
        ("cached on a function", format!("function g(){{var c=g.k||(g.k=check(add));if(c==={number}){{return add(...arguments)}}else{{{HANG}}}}}\nconsole.log(g(1,2));")),
        ("cached by assignment", format!("var o={{}};o.k=check(add);\nif(o.k!=={number}){HANG}\n{used}")),
        ("switch", format!("switch(check(add)){{case {number}:{used}break;default:{HANG}}}")),
        ("logs on a mismatch", format!("if(check(add)!=={number})console.log('changed');\n{used}")),
        ("throws on a mismatch", format!("if(check(add)!=={number})throw new Error('changed');\n{used}")),
        ("exits on a mismatch", format!("check(add)==={number}||process.exit(3);\n{used}")),
        ("result of a function", format!("function ok(){{return check(add)==={number}}}\nif(!ok()){HANG}\n{used}")),
        ("text by String", format!("if(digest(String(add))!=={number}){HANG}\n{used}")),
        ("text by a sum", format!("if(digest(''+add)!=={number}){HANG}\n{used}")),
        ("text by a template", format!("if(digest(`${{add}}`)!=={number}){HANG}\n{used}")),
        ("text by a borrowed method", format!("if(digest(Function.prototype.toString.call(add))!=={number}){HANG}\n{used}")),
        ("text in a variable", format!("var t=add.toString();var h=digest(t);\nif(h!=={number}){HANG}\n{used}")),
        ("text through a property", format!("var o={{}};o.t=add.toString();var u=o.t;var v=u+'';\nif(digest(v)!=={number}){HANG}\n{used}")),
        ("hash in the open", format!("var t=add.toString(),h=7;for(var i=0;i<t.length;i++)h=(h*31+t.charCodeAt(i))|0;\nif(h!=={number}){HANG}\n{used}")),
        ("as text", format!("if(check(add).toString(16)!==({number}).toString(16)){HANG}\n{used}")),
        ("as stored text", format!("if(String(check(add))!=='{number}'){HANG}\n{used}")),
        ("one reader calls another", format!("function outer(q){{return check(q)}}\nif(outer(add)!=={number}){HANG}\n{used}")),
        ("steps in reverse order", format!("var t,u,v;\nfunction last(){{if(v!=={number}){HANG}}}\nfunction third(){{v=u}}\nfunction second(){{u=digest(t)}}\nfunction first(){{t=add.toString()}}\nfirst();second();third();last();\n{used}")),
        ("two locks", format!("if(check(add)!=={number}){HANG}\nif(check(mul)!=={}){HANG}\nconsole.log(add(1,2),mul(2,3));\n", digest(OTHER))),
    ];
    let mut rows: Vec<(String, String)> = locks
        .into_iter()
        .map(|(label, lock)| {
            (
                label.to_string(),
                format!("{HASH}{TARGET}\n{OTHER}\n{lock}\n"),
            )
        })
        .collect();
    let arrow = "(a,b)=>a+b";
    rows.push((
        "an arrow".to_string(),
        format!(
            "{HASH}const add={arrow};\nif(check(add)!=={}){HANG}\n{used}",
            digest(arrow)
        ),
    ));
    let named = "function(a,b){return a+b}";
    rows.push((
        "a function expression".to_string(),
        format!(
            "{HASH}var add={named};\nif(check(add)!=={}){HANG}\n{used}",
            digest(named)
        ),
    ));
    let locked = format!("function outer(a,b){{if(check(add)!=={number}){HANG}return add(a,b)}}");
    rows.push((
        "a lock on a function that holds a lock".to_string(),
        format!(
            "{HASH}{TARGET}\n{locked}\nif(check(outer)!=={}){HANG}\nconsole.log(outer(1,2));\n",
            digest(&locked)
        ),
    ));
    rows
}

fn unrelated_values() -> String {
    (0..UNRELATED_VALUES)
        .map(|at| format!("var spare{at}={at};\n"))
        .collect()
}

fn ordinary() -> Vec<(&'static str, String)> {
    let rest = "console.log(digest('a'),add(1,2));\n";
    vec![
        ("a text hash", format!("{HASH}{TARGET}\nif(digest('abc')==={}){{console.log('abc')}}\n{rest}", digest("abc"))),
        ("a hash of a function nobody compares", format!("{HASH}{TARGET}\nvar seen={{}};seen[check(add)]=1;\n{rest}")),
        ("a function handed to a sorter", format!("{HASH}{TARGET}\nif([2,1].sort(add).length===2){{console.log('two')}}\n{rest}")),
        ("a function's text searched", format!("{HASH}{TARGET}\nif(add.toString().indexOf('native code')===-1){{console.log('own')}}\n{rest}")),
        ("a value that has a text", format!("{HASH}{TARGET}\nfunction key(v){{return digest(v.toString())}}\nif(key(5)==={}){{console.log('five')}}\n{rest}", digest("5"))),
        ("a hash compared with a value the program does not store", format!("{HASH}{TARGET}\nvar other=process.argv.length;\nif(check(add)===other){{console.log('same')}}\n{rest}")),
        ("two hashes compared", format!("{HASH}{TARGET}\n{OTHER}\nif(check(add)===check(mul)){{console.log('same')}}\n{rest}")),
    ]
}

fn hidden_reads() -> Vec<(String, String)> {
    let number = digest(TARGET);
    let digest_of_text = "digest(f.toString())";
    let locked = |head: &str, read: &str| {
        let hash = HASH.replacen(digest_of_text, &format!("digest({read})"), 1);
        assert_ne!(hash, HASH);
        format!(
            "{head}{hash}{TARGET}\nif(check(add)!=={number}){{console.log('TAMPERED')}}\nconsole.log(add(1,2));var note='al'+'pha';console.log(note);\n"
        )
    };
    let array = "var names=['log','toString','length'];";
    let decoder = "function names(){var list=['log','toString','length'];names=function(){return list};return names()}function name(i){i=i-3;var list=names();return list[i]}";
    [
        ("split", locked("", "f['toStr'+'ing']()")),
        ("in an array", locked(array, "f[names[1]]()")),
        ("behind a decoder", locked(decoder, "f[name(4)]()")),
    ]
    .map(|(label, source)| (label.to_string(), source))
    .to_vec()
}

fn assert_like_node(rows: &[(String, String)]) {
    let Some(node) = node_or_skip() else {
        return;
    };
    let modes: [Mode<'_>; 2] = [("default", &default_lane), ("unsafe", &unsafe_lane)];
    let wrong = node_rows::mismatches(&node, rows, &modes);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_lock_whose_hash_helpers_were_flattened_prints_like_the_input() {
    let rows: Vec<(String, String)> = HANGING
        .iter()
        .map(|name| (name.to_string(), flattened(name)))
        .collect();
    assert_like_node(&rows);
}

#[test]
fn a_lock_with_edited_hash_helpers_prints_like_the_input() {
    let rows: Vec<(String, String)> = EDITED
        .iter()
        .flat_map(|name| {
            [
                (format!("flattened {name}"), edited(&flattened(name))),
                (
                    name.to_string(),
                    edited(&fixture(&format!("lock-integrity--{name}-1.js"))),
                ),
            ]
        })
        .collect();
    assert_like_node(&rows);
}

#[test]
fn a_lock_with_its_comparison_turned_around_prints_like_the_input() {
    let rows: Vec<(String, String)> = HANGING
        .iter()
        .flat_map(|name| {
            [
                (format!("flattened {name}"), turned_around(&flattened(name))),
                (
                    name.to_string(),
                    turned_around(&fixture(&format!("lock-integrity--{name}-1.js"))),
                ),
            ]
        })
        .collect();
    assert_like_node(&rows);
}

#[test]
fn a_lock_of_any_other_make_prints_like_the_input() {
    assert_like_node(&hand_written());
}

#[test]
fn a_lock_in_a_large_program_passes_the_input_through_with_a_note() {
    for (label, lock) in hand_written() {
        let source = format!("{}{lock}", unrelated_values());
        for unsafe_transforms in [false, true] {
            let (code, passed) = run(&source, unsafe_transforms);
            assert!(
                passed && code == source,
                "{label}, unsafe {unsafe_transforms}"
            );
        }
    }
}

#[test]
fn a_lock_whose_checked_text_would_change_passes_the_input_through_with_a_note() {
    for (label, source) in hand_written() {
        for unsafe_transforms in [false, true] {
            let (code, passed) = run(&source, unsafe_transforms);
            assert!(
                passed && code == source,
                "{label}, unsafe {unsafe_transforms}:\n{code}"
            );
        }
    }
}

#[test]
fn a_lock_whose_text_read_is_hidden_until_it_is_decoded_passes_the_input_through() {
    let rows = hidden_reads();
    for (label, source) in &rows {
        for unsafe_transforms in [false, true] {
            let (code, passed) = run(source, unsafe_transforms);
            assert!(
                passed && code == *source,
                "{label}, unsafe {unsafe_transforms}:\n{code}"
            );
        }
    }
    assert_like_node(&rows);
}

#[test]
fn a_lock_whose_checked_text_is_printed_as_it_was_does_not_stop_the_rest() {
    let target = "function add(a, b) {\n  return a + b;\n}";
    let source = format!(
        "{HASH}{target}\nif(check(add)!=={}){HANG}\nconsole.log(add(1,2)),console.log(3);\n",
        digest(target)
    );
    for unsafe_transforms in [false, true] {
        let (code, passed) = run(&source, unsafe_transforms);
        assert!(!passed && code.contains(target) && code != source, "{code}");
    }
    assert_like_node(&[("kept text".to_string(), source)]);
}

#[test]
fn ordinary_code_that_hashes_or_reads_text_is_still_rewritten() {
    let rows: Vec<(String, String)> = ordinary()
        .into_iter()
        .map(|(label, source)| (label.to_string(), source))
        .collect();
    for (label, source) in &rows {
        for unsafe_transforms in [false, true] {
            let (code, passed) = run(source, unsafe_transforms);
            assert!(!passed && code != *source, "{label}:\n{code}");
        }
    }
}
