use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{mismatches, node_or_skip};

const MARKER: &str = "untwist_use";

const PROGRAM: &str = "function table() {
  const words = [\"alpha\", \"beta\", \"gamma\", \"log\", \"same\", \"other\", \"delta\"];
  table = function () { return words; };
  return table();
}
function dec(index, key) {
  index = index - 100;
  const words = table();
  let word = words[index];
  return word;
}
function main() {
  let C = { aw: 890, ax: 7 };
  KIND D = C;
  function pick(a, b) { return dec(a - D.aw, b); }
BODY
  console.log(pick(990, 1), pick(991, 2), pick(996, 3));
}
main();
";

const DEAD_TEST: &str = "pick(994, 1) !== pick(994, 2)";

const WRITES: [&str; 9] = [
    "C = true;",
    "C.aw = 891;",
    "C.aw++;",
    "C.aw += 1;",
    "D.aw = 891;",
    "C = { aw: 891, ax: 7 };",
    "C = dec(\"x\", C);",
    "C.aw = 891; C = dec; new dec(C);",
    "console.log(C = null);",
];

const ALIAS_WRITES: [&str; 3] = ["D = true;", "D = { aw: 891 };", "C = D = dec;"];

const DEAD_PLACES: [(&str, &str); 4] = [
    ("branch", "if (DEAD) { USE }"),
    ("else", "if (!(DEAD)) { console.log(1); } else { USE }"),
    (
        "nested",
        "if (DEAD) { if (console) { USE } } else { console.log(1); }",
    ),
    (
        "conditional",
        "DEAD ? (function () { USE })() : console.log(1);",
    ),
];

const LIVE_PLACES: [(&str, &str); 14] = [
    ("no branch", "USE"),
    ("live branch", "if (pick(994, 1) === pick(994, 2)) { USE }"),
    ("else of a dead test", "if (DEAD) { console.log(1); } else { USE }"),
    ("after a dead copy", "if (DEAD) { USE } if (pick(994, 1)) { USE }"),
    (
        "hoisted function called early",
        "early(); function early() { if (pick(994, 1)) { USE } }",
    ),
    (
        "second round of a loop",
        "for (let i = 0; i < 2; i++) { console.log(pick(990, i)); if (i === 0) { USE } }",
    ),
    (
        "callback",
        "[1, 2].forEach(function (n) { if (n === 1) { USE } console.log(pick(990, n)); });",
    ),
    (
        "generator",
        "const g = (function* () { yield pick(990, 1); if (pick(994, 1)) { USE } yield pick(990, 1); })(); console.log(g.next().value, g.next().value);",
    ),
    ("logical right", "pick(994, 1) && (function () { USE })();"),
    ("conditional", "pick(994, 1) ? (function () { USE })() : 0;"),
    (
        "catch",
        "try { if (pick(994, 1)) { throw 1; } } catch (e) { USE }",
    ),
    ("finally", "try { if (DEAD) { USE } } finally { if (console) { USE } }"),
    (
        "switch",
        "switch (pick(994, 1)) { case 'same': USE break; default: console.log(2); }",
    ),
    ("test decided at run time", "if (Date.now() > 1) { USE }"),
];

const UNLISTED_WRITES: [&str; 4] = [
    "[C] = [{ aw: 891 }];",
    "for (C of [{ aw: 891 }]) { }",
    "delete C.aw;",
    "({ C } = { C: { aw: 891 } });",
];

fn with_body(kind: &str, body: &str) -> String {
    PROGRAM.replace("BODY", body).replace("KIND", kind)
}

fn program(kind: &str, place: &str, used: &str) -> String {
    with_body(kind, &place.replace("USE", used).replace("DEAD", DEAD_TEST))
}

fn over(places: &[(&str, &str)]) -> Vec<(String, String)> {
    let own = WRITES.map(|used| ("const", used));
    let aliased = ALIAS_WRITES.map(|used| ("let", used));
    places
        .iter()
        .flat_map(|(name, place)| {
            own.iter()
                .chain(&aliased)
                .map(move |(kind, used)| (format!("{name}: {used}"), program(kind, place, used)))
        })
        .collect()
}

fn lane(source: &str, unsafe_transforms: bool) -> String {
    Pipeline::new(Options {
        unsafe_transforms,
        ..Options::default()
    })
    .run(source)
    .code()
    .to_string()
}

fn code(source: &str) -> String {
    lane(source, true)
}

fn is_decoded(code: &str) -> bool {
    code.contains("console.log(\"alpha\", \"beta\", \"delta\")") && !code.contains("dec(")
}

fn wrong(programs: &[(String, String)]) -> Vec<String> {
    let Some(node) = node_or_skip() else {
        return Vec::new();
    };
    let default = |source: &str| lane(source, false);
    mismatches(&node, programs, &[("default", &default), ("unsafe", &code)])
}

#[test]
fn a_write_in_a_dead_branch_does_not_keep_the_strings_encoded() {
    let left: Vec<_> = over(&DEAD_PLACES)
        .into_iter()
        .map(|(label, source)| (label, code(&source)))
        .filter(|(_, output)| !is_decoded(output) || output.contains(MARKER))
        .collect();
    assert!(left.is_empty(), "{left:#?}");
}

#[test]
fn a_write_in_a_dead_branch_prints_like_its_input() {
    assert_eq!(wrong(&over(&DEAD_PLACES)), Vec::<String>::new());
}

#[test]
fn a_write_that_runs_prints_like_its_input() {
    let programs = over(&LIVE_PLACES);
    for (label, source) in &programs {
        assert!(!code(source).contains(MARKER), "{label}");
    }
    assert_eq!(wrong(&programs), Vec::<String>::new());
}

#[test]
fn a_write_the_guess_does_not_know_keeps_the_strings_encoded() {
    for used in UNLISTED_WRITES {
        let source = program("const", "if (DEAD) { USE }", used);
        let output = code(&source);
        assert!(!is_decoded(&output), "{used}: {output}");
        assert!(!output.contains(MARKER), "{used}: {output}");
        assert_eq!(wrong(&[(used.to_string(), source)]), Vec::<String>::new());
    }
}

#[test]
fn two_writes_whose_tests_need_each_other_print_like_their_input() {
    let crossed = "  let E = { bw: 890 };
  function other(a, b) { return dec(a - E.bw, b); }
  if (FIRST) { E = { bw: 891 }; }
  if (SECOND) { C.aw = 891; }
  console.log(other(990, 1));";
    let programs: Vec<(String, String)> = [
        ("!==", "!=="),
        ("===", "!=="),
        ("!==", "==="),
        ("===", "==="),
    ]
    .iter()
    .map(|(first, second)| {
        let body = crossed
            .replace("FIRST", &format!("pick(994, 1) {first} 'same'"))
            .replace("SECOND", &format!("other(994, 1) {second} 'same'"));
        (format!("{first}, {second}"), with_body("const", &body))
    })
    .collect();
    let first = code(&programs[0].1);
    assert!(is_decoded(&first), "{first}");
    assert_eq!(wrong(&programs), Vec::<String>::new());
}

#[test]
fn a_failed_guess_about_a_write_does_not_cost_the_other_guesses() {
    let live = with_body("const", "if (Date.now() > 1) { C.aw = 891; }");
    let dead = with_body(
        "const",
        &format!("if ({DEAD_TEST}) {{ Object.keys(C).push(C); }}"),
    )
    .replace("let C", "const C")
    .replace("table", "chart")
    .replace("dec(", "read(")
    .replace("main", "start");
    let alone = code(&dead);
    assert!(is_decoded(&alone), "{alone}");
    let both = format!("{live}\n{dead}");
    let output = code(&both);
    assert!(
        is_decoded(&output) || output.contains("console.log(\"alpha\", \"beta\", \"delta\")"),
        "{output}"
    );
    assert!(output.contains("dec("), "{output}");
    assert!(!output.contains("read("), "{output}");
    assert_eq!(wrong(&[("both".to_string(), both)]), Vec::<String>::new());
}
