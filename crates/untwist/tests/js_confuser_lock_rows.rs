use std::path::Path;

use untwist::{Options, Pipeline, INTEGRITY_TEXT_CHANGED};
use untwist_testing::js_files_in;
use untwist_testing::node_rows::{self, node_or_skip, Mode};

const HIDDEN_READS: [&str; 6] = [
    "split",
    "concealed",
    "concealed-renamed",
    "concealed-flattened",
    "preset-low",
    "preset-medium",
];
const REMOVED: [(&str, bool); 4] = [
    ("split", false),
    ("split", true),
    ("concealed", true),
    ("concealed-renamed", true),
];
const HASH_CONSTANTS: [&str; 2] = ["1103547991", "0x41c6ce57"];
const TARGET_NUMBER: &str = "=== ";
const CONCEALED_HASH: &str = "8593034663274542";
const OTHER_HASH: &str = "8593034663274543";
const HANG: &str = "else{while(true){}}";
const LOG: &str = "else{console.log('TAMPERED')}";
const GUARD: &str = "||(";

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

const LANES: [Mode<'static>; 2] = [("default", &default_lane), ("unsafe", &unsafe_lane)];

fn sample(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data/js_confuser_locks")
        .join(format!("{name}.js"));
    std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

fn fixture(name: &str) -> String {
    js_files_in("fixtures/js-confuser")
        .into_iter()
        .find(|(found, _)| found.ends_with(&format!("/{name}")))
        .map(|(_, source)| source)
        .unwrap_or_else(|| panic!("{name} is missing"))
}

fn assert_like_node(rows: &[(String, String)], modes: &[Mode<'_>]) {
    let Some(node) = node_or_skip() else {
        return;
    };
    let wrong = node_rows::mismatches(&node, rows, modes);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

fn holds_the_hash(code: &str) -> bool {
    HASH_CONSTANTS.iter().any(|part| code.contains(part))
}

struct Lock {
    source: String,
    owner: String,
    key: String,
}

fn logging(source: &str) -> Lock {
    assert_eq!(source.matches(HANG).count(), 1);
    let at = source.find(HANG).expect("a guard");
    let guard = source[..at].rfind(GUARD).expect("a guard");
    let open = source[..guard].rfind('=').expect("a cache") + 1;
    let (owner, key) = source[open..guard].split_once('.').expect("a cache");
    Lock {
        source: source.replacen(HANG, LOG, 1),
        owner: owner.to_string(),
        key: key.to_string(),
    }
}

fn split_key(key: &str) -> String {
    format!("'{}'+'{}'", &key[..1], &key[1..])
}

fn cache_uses(lock: &Lock) -> Vec<(String, String)> {
    let Lock { source, owner, key } = lock;
    let key = split_key(key);
    let after = [
        (
            "listed",
            format!("console.log(Object.keys({owner}).length);"),
        ),
        (
            "own names",
            format!("console.log(Object.getOwnPropertyNames({owner}).length);"),
        ),
        (
            "enumerated",
            format!("var seen=0;for(var k in {owner})seen++;console.log(seen);"),
        ),
        ("read", format!("console.log(typeof {owner}[{key}]);")),
        (
            "through an alias",
            format!("var held={owner};console.log(typeof held[{key}]);"),
        ),
        (
            "through an instance",
            format!("console.log(typeof new {owner}().constructor[{key}]);"),
        ),
        (
            "copied",
            format!("console.log(Object.keys(Object.assign({{}},{owner})).length);"),
        ),
    ]
    .map(|(label, code)| (label.to_string(), format!("{source};{code}\n")));
    let before = [
        ("set", format!("{owner}[{key}]=5;")),
        (
            "set by a copy",
            format!("var bag={{}};bag[{key}]=5;Object.assign({owner},bag);"),
        ),
    ]
    .map(|(label, code)| (label.to_string(), format!("{code}{source}\n")));
    after.into_iter().chain(before).collect()
}

fn locks() -> Vec<Lock> {
    [
        "lock-integrity--greeting-1.js",
        "cff+lock-integrity--greeting-1.js",
    ]
    .iter()
    .map(|name| logging(&fixture(name)))
    .collect()
}

#[test]
fn a_lock_that_hides_its_text_read_prints_like_the_input() {
    let rows: Vec<(String, String)> = HIDDEN_READS
        .iter()
        .map(|name| (name.to_string(), sample(name)))
        .collect();
    assert_like_node(&rows, &LANES);
}

#[test]
fn a_lock_that_hides_its_text_read_is_removed_or_passes_the_input_through() {
    for name in HIDDEN_READS {
        let source = sample(name);
        for unsafe_transforms in [false, true] {
            let (code, passed) = run(&source, unsafe_transforms);
            let removed = REMOVED.contains(&(name, unsafe_transforms));
            assert_eq!(passed, !removed, "{name}, unsafe {unsafe_transforms}");
            assert_eq!(code == source, passed, "{name}, unsafe {unsafe_transforms}");
            assert_eq!(holds_the_hash(&code), passed, "{name}:\n{code}");
        }
    }
}

#[test]
fn a_hidden_lock_that_fires_in_the_input_is_kept() {
    let source = sample("split").replacen(HANG, LOG, 1);
    let at = source.find("===").expect("a test") + 3;
    let digit = if source[at..].starts_with('1') {
        "2"
    } else {
        "1"
    };
    let wrong = format!("{}{digit}{}", &source[..at], &source[at + 1..]);
    assert!(holds_the_hash(&wrong) && !wrong.contains(TARGET_NUMBER));
    assert_like_node(&[("wrong number".to_string(), wrong)], &LANES);
}

#[test]
fn a_cache_property_that_code_can_reach_keeps_the_lock_in_the_default_lane() {
    let rows: Vec<(String, String)> = locks().iter().flat_map(cache_uses).collect();
    assert_like_node(&rows, &LANES[..1]);
}

#[test]
fn a_hidden_lock_that_stores_another_hash_does_not_stop_the_decode() {
    let source = logging(&sample("concealed")).source;
    let changed = source.replacen(CONCEALED_HASH, OTHER_HASH, 1);
    assert_ne!(changed, source);
    let (_, passed) = run(&changed, false);
    assert!(!passed);
    assert_like_node(&[("another hash".to_string(), changed)], &LANES);
}

#[test]
fn a_guard_that_hands_out_its_own_function_keeps_the_lock_in_the_default_lane() {
    let rows: Vec<(String, String)> = locks()
        .into_iter()
        .map(|lock| {
            let open = lock.source.find("...arguments").expect("a call");
            let at = lock.source[..open].rfind("return ").expect("a return");
            let listed = "console.log(Object.keys(arguments.callee).length);";
            let source = format!("{}{listed}{}", &lock.source[..at], &lock.source[at..]);
            (lock.owner, source)
        })
        .collect();
    assert_like_node(&rows, &LANES[..1]);
}

#[test]
fn a_locked_function_that_is_only_called_loses_its_lock_in_both_lanes() {
    for lock in locks() {
        let Lock { source, owner, .. } = &lock;
        let uses = [
            String::new(),
            format!("console.log(typeof {owner});"),
            format!("{owner}.call(null,'a','b');"),
            format!("{owner}.apply(null,['a','b']);"),
        ];
        let rows: Vec<(String, String)> = uses
            .into_iter()
            .map(|code| (code.clone(), format!("{source};{code}\n")))
            .collect();
        for (label, source) in &rows {
            for (lane, transform) in LANES {
                let code = transform(source);
                assert!(!holds_the_hash(&code), "{label} ({lane}):\n{code}");
            }
        }
        assert_like_node(&rows, &LANES);
    }
}
