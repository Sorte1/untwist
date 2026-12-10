use std::path::{Path, PathBuf};

use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{self, node_or_skip, Mode};

fn fixture(name: &str) -> String {
    let path: PathBuf = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/closure")
        .join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|err| panic!("{}: {err}", path.display()))
}

fn transformed(unsafe_transforms: bool, text: &str) -> String {
    let options = Options {
        unsafe_transforms,
        unpack: false,
        jsx: false,
        ..Options::default()
    };
    Pipeline::new(options).run(text).code().to_string()
}

fn tampered(name: &str, from: &str, to: &str) -> String {
    let text = fixture(name);
    assert!(text.contains(from), "{name} does not hold {from}");
    text.replacen(from, to, 1)
}

const EARLY: &str = "advanced-es5--class-early-return-1.js";
const IDENTITY: &str = "advanced-es5--class-identity-1.js";
const MARK: &str = " is not an iterable or ArrayLike";
const RUN: &str = "var u=r,v=u.next().value,w=u.next().value;";

fn refusals() -> Vec<(String, String)> {
    vec![
        (
            "probe read again".to_string(),
            tampered(
                EARLY,
                RUN,
                "var u=r,v=u.next().value,w=u.next().value;console.log(typeof t);",
            ),
        ),
        (
            "other message".to_string(),
            tampered(EARLY, MARK, " is not iterable"),
        ),
        (
            "Symbol written".to_string(),
            format!("Symbol.iterator2=1;Symbol=Symbol;\n{}", fixture(EARLY)),
        ),
        (
            "with in the program".to_string(),
            format!("{}\nwith({{}}){{}}\n", fixture(EARLY)),
        ),
    ]
}

#[test]
fn an_inlined_make_iterator_run_becomes_an_array_pattern_under_unsafe() {
    let code = transformed(true, &fixture(EARLY));
    assert!(code.contains("var [v, w] = l;"), "{code}");
    assert!(!code.contains(MARK), "{code}");
}

#[test]
fn an_inlined_make_iterator_feeding_a_loop_becomes_a_native_iterator_read() {
    let code = transformed(true, &fixture(IDENTITY));
    assert!(code.contains("E = F[Symbol.iterator]();"), "{code}");
    assert!(!code.contains(MARK), "{code}");
}

#[test]
fn the_default_lane_keeps_an_inlined_make_iterator() {
    let code = transformed(false, &fixture(EARLY));
    assert!(code.contains(MARK), "{code}");
    assert!(!code.contains("var [v, w]"), "{code}");
}

#[test]
fn an_iterator_read_twice_keeps_its_steps_but_reads_natively() {
    let text = tampered(
        EARLY,
        RUN,
        "var u=r,v=u.next().value,w=u.next().value;console.log(u===r);",
    );
    let code = transformed(true, &text);
    assert!(!code.contains("var [v, w]"), "{code}");
    assert!(code.contains("r = l[Symbol.iterator]();"), "{code}");
}

#[test]
fn an_inlined_make_iterator_the_premise_cannot_cover_is_kept() {
    for (label, text) in refusals() {
        let code = transformed(true, &text);
        assert!(!code.contains("var [v, w]"), "{label}: {code}");
        assert!(!code.contains("[Symbol.iterator]()"), "{label}: {code}");
    }
}

#[test]
fn inlined_make_iterator_rows_run_like_node() {
    let Some(node) = node_or_skip() else {
        return;
    };
    let mut programs: Vec<(String, String)> = vec![
        ("early return".to_string(), fixture(EARLY)),
        (
            "read twice".to_string(),
            tampered(
                EARLY,
                RUN,
                "var u=r,v=u.next().value,w=u.next().value;console.log(u===r);",
            ),
        ),
    ];
    programs.extend(refusals());
    let run_unsafe = |text: &str| transformed(true, text);
    let modes: [Mode<'_>; 1] = [("unsafe", &run_unsafe)];
    let wrong = node_rows::mismatches(&node, &programs, &modes);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
