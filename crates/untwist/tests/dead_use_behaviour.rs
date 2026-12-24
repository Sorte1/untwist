use std::time::Duration;

use oxc_allocator::Allocator;

use untwist::{Options, Output, Pipeline, Plugins, RenameMode, SnapshotCode, Stage};
use untwist_core::pass::Pass;
use untwist_testing::node_rows::{mismatches, node_or_skip};

const LAYERED: &str = include_str!("data/dead_use_behaviour/big3-n2.js");
const MARKER: &str = "untwist_use";
const SNAPSHOT_ROOM: usize = 1 << 20;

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
function change(o) { if (o) { o.aw = 891; } return o; }
function Changer(o) { o.aw = 891; }
function main() {
  const C = { aw: 890, ax: 7 };
  const D = C;
  function pick(a, b) { return dec(a - D.aw, b); }
BODY
  console.log(pick(990, 1), pick(991, 2), pick(996, 3));
}
main();
";

const SPLIT_TAIL: &str = "
// src/help.js
function help(x) { return x + Math.random(); }
const other = help(3);

// src/index.js
main();
console.log(other);
export { main };
";

const DEAD_TEST: &str = "pick(994, 1) !== pick(994, 2)";

const USES: [&str; 8] = [
    "change(C);",
    "new Changer(C);",
    "change(D);",
    "change([C][0]);",
    "change({ C }.C);",
    "Object.assign(C, { aw: 891 });",
    "Reflect.set(D, 'aw', 891);",
    "console.log(C.length, change(C).aw);",
];

const LIVE_PLACES: [(&str, &str); 14] = [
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
        "test that changes in the loop",
        "let seen = 0; while (seen < 3) { if (seen === 1) { USE } console.log(pick(990, 1)); seen++; }",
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
    (
        "test decided at run time",
        "if (Date.now() > 1) { USE }",
    ),
];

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

const CROSSED: &str = "  const E = { bw: 890 };
  const F = E;
  function other(a, b) { return dec(a - F.bw, b); }
  if (FIRST) { change(E); E.length; }
  if (SECOND) { change(C); C.length; }
  console.log(other(990, 1));";

fn with_body(body: &str) -> String {
    PROGRAM.replace("BODY", body)
}

fn program(place: &str, used: &str) -> String {
    with_body(&place.replace("USE", used).replace("DEAD", DEAD_TEST))
}

fn options() -> Options {
    Options {
        unsafe_transforms: true,
        ..Options::default()
    }
}

fn ran(source: &str, options: Options) -> Output {
    Pipeline::new(options).run(source)
}

fn code(source: &str) -> String {
    ran(source, options()).code().to_string()
}

fn is_decoded(code: &str) -> bool {
    code.contains("console.log(\"alpha\", \"beta\", \"delta\")") && !code.contains("dec(")
}

fn wrong(programs: &[(String, String)]) -> Vec<String> {
    let Some(node) = node_or_skip() else {
        return Vec::new();
    };
    let default = |source: &str| ran(source, Options::default()).code().to_string();
    mismatches(&node, programs, &[("default", &default), ("unsafe", &code)])
}

fn over(places: &[(&str, &str)]) -> Vec<(String, String)> {
    places
        .iter()
        .flat_map(|(name, place)| {
            USES.map(|used| (format!("{name}: {used}"), program(place, used)))
        })
        .collect()
}

#[test]
fn uses_in_a_dead_branch_do_not_keep_the_strings_encoded() {
    for (label, source) in over(&DEAD_PLACES) {
        let output = code(&source);
        assert!(is_decoded(&output), "{label}: {output}");
        assert!(!output.contains(MARKER), "{label}: {output}");
    }
}

#[test]
fn a_layered_sample_whose_dead_code_uses_its_objects_decodes_and_prints_like_its_input() {
    let decoded = code(LAYERED);
    assert!(!decoded.contains(MARKER), "{decoded}");
    assert!(!decoded.contains("while (true)"), "{decoded}");
    assert!(decoded.len() < 1_000, "{decoded}");
    let sample = [("big3-n2".to_string(), LAYERED.to_string())];
    assert_eq!(wrong(&sample), Vec::<String>::new());
}

#[test]
fn uses_in_a_dead_branch_print_like_their_input() {
    assert_eq!(wrong(&over(&DEAD_PLACES)), Vec::<String>::new());
}

#[test]
fn a_use_that_runs_prints_like_its_input_control() {
    let programs = over(&LIVE_PLACES);
    for (label, source) in &programs {
        assert!(!code(source).contains(MARKER), "{label}");
    }
    assert_eq!(wrong(&programs), Vec::<String>::new());
}

#[test]
fn two_objects_whose_branches_need_each_other_print_like_their_input() {
    let own = "pick(994, 1)";
    let others = "other(994, 1)";
    let tests = [
        (format!("{own} !== 'same'"), format!("{others} !== 'same'")),
        (format!("{own} === 'same'"), format!("{others} !== 'same'")),
        (format!("{own} !== 'same'"), format!("{others} === 'same'")),
        (format!("{own} === 'same'"), format!("{others} === 'same'")),
    ];
    let programs: Vec<(String, String)> = tests
        .iter()
        .map(|(first, second)| {
            let body = CROSSED.replace("FIRST", first).replace("SECOND", second);
            (format!("{first}, {second}"), with_body(&body))
        })
        .collect();
    assert!(
        is_decoded(&code(&programs[0].1)),
        "{}",
        code(&programs[0].1)
    );
    assert_eq!(wrong(&programs), Vec::<String>::new());
}

#[test]
fn a_dead_use_beside_a_live_one_of_another_object_keeps_the_input_s_meaning() {
    let body = CROSSED
        .replace("FIRST", "Date.now() > 1")
        .replace("SECOND", "other(994, 1) !== 'same'");
    let source = with_body(&body);
    assert!(!code(&source).contains(MARKER));
    assert_eq!(
        wrong(&[("one guess fails".to_string(), source)]),
        Vec::<String>::new()
    );
}

#[test]
fn a_branch_inside_code_that_is_written_out_twice_prints_like_its_input() {
    let places = [
        ("inlined helper", "const step = (x) => { if (x !== pick(994, 2)) { USE } return x; }; console.log(step('same'), step('other'));"),
        ("unrolled switch", "const order = '1|0'.split('|'); let at = 0; while (true) { switch (order[at++]) { case '0': if (DEAD) { USE } continue; case '1': if (at > 5) { USE } continue; } break; }"),
    ];
    let programs = over(&places);
    for (label, source) in &programs {
        assert!(!code(source).contains(MARKER), "{label}");
    }
    assert_eq!(wrong(&programs), Vec::<String>::new());
}

#[test]
fn code_that_reads_its_own_text_prints_like_its_input() {
    let places = [
        ("length", "function own() { if (DEAD) { USE } return 1; } if (own.toString().length > 60) { console.log('long'); } else { console.log('short'); }"),
        ("search", "function own() { if (DEAD) { USE } return 1; } console.log(('' + own).indexOf('untwist') === -1);"),
    ];
    for (label, source) in over(&places) {
        let output = code(&source);
        assert!(!output.contains(MARKER), "{label}: {output}");
    }
    let searched = over(&places[1..]);
    assert_eq!(wrong(&searched), Vec::<String>::new());
}

#[test]
fn a_run_that_stops_early_shows_no_marker() {
    let source = program(DEAD_PLACES[0].1, USES[0]);
    let live = program(LIVE_PLACES[0].1, USES[0]);
    let mut stopped = 0;
    for source in [&source, &live] {
        for step in 0..60 {
            let limits = [
                Options {
                    max_iterations: Some(step),
                    ..options()
                },
                Options {
                    fuel: Some(u64::from(step) * 40),
                    ..options()
                },
                Options {
                    timeout: Some(Duration::from_micros(u64::from(step) * 100)),
                    ..options()
                },
                Options {
                    max_memory: Some(u64::from(step) * 100_000),
                    ..options()
                },
            ];
            for limit in limits {
                let output = ran(source, limit);
                stopped += usize::from(!output.budget_hits.is_empty());
                assert!(!output.code().contains(MARKER), "{step}: {}", output.code());
                assert!(output
                    .notes
                    .iter()
                    .all(|note| !note.message.contains(MARKER)));
            }
        }
    }
    assert!(stopped > 0);
}

#[test]
fn no_part_of_the_output_shows_a_marker() {
    for place in [DEAD_PLACES[0].1, LIVE_PLACES[0].1] {
        let asked = Options {
            source_map: true,
            decoded_strings: true,
            stage_snapshots: Some(SNAPSHOT_ROOM),
            ..options()
        };
        let source = program(place, USES[0]);
        let output = ran(&source, asked);
        assert!(!output.code().contains(MARKER));
        assert_eq!(output.code(), code(&source));
        let maps = output
            .source_maps
            .iter()
            .flatten()
            .map(|map| map.to_json_string());
        let shown = output.snapshots.iter().filter_map(|row| match &row.code {
            SnapshotCode::Text(text) => Some(text.clone()),
            _ => None,
        });
        let decoded = output.decoded_strings.iter().map(|site| site.value.clone());
        let notes = output.notes.iter().map(|note| note.message.clone());
        for text in maps.chain(shown).chain(decoded).chain(notes) {
            assert!(!text.contains(MARKER), "{text}");
        }
        assert!(!output.snapshots.is_empty());
    }
}

#[test]
fn an_input_that_holds_the_name_keeps_it() {
    let place = "if (DEAD) { USE } console.log('untwist_use', typeof untwist_use);";
    let source = program(place, USES[0]);
    let output = code(&source);
    assert!(is_decoded(&output), "{output}");
    assert_eq!(output.matches(MARKER).count(), 2, "{output}");
    let escaped = source
        .replace("typeof untwist_use", "typeof \\u0075ntwist_use")
        .replace("'untwist_use'", "'x'");
    let bound = format!("function \\u0075ntwist_use(x) {{ return x; }}\n{escaped}");
    let programs = [
        ("plain".to_string(), source),
        ("escaped".to_string(), escaped),
        ("bound".to_string(), bound),
    ];
    assert_eq!(wrong(&programs), Vec::<String>::new());
}

#[test]
fn the_name_avoids_every_input_of_the_run() {
    let source = program(DEAD_PLACES[0].1, USES[0]);
    let beside = "console.log('untwist_use');";
    let output = Pipeline::new(options()).run_many(&[source.as_str(), beside]);
    assert!(is_decoded(&output.codes[0]), "{}", output.codes[0]);
    assert!(output.codes[1].contains(MARKER));
}

fn every_file(output: &Output) -> Vec<String> {
    let bundle = output.bundle.iter();
    let modules = bundle.flat_map(|bundle| bundle.modules.iter().map(|module| module.code.clone()));
    output.codes.iter().cloned().chain(modules).collect()
}

fn shows_a_marker_or_a_name_made_from_it(text: &str) -> bool {
    text.to_lowercase().replace('_', "").contains("untwistuse")
}

#[test]
fn no_name_is_made_from_a_marker() {
    let uses = [
        "const held = C; console.log(held);",
        "const made = change(C); const next = made; console.log(next);",
        "const { ax } = C; console.log(ax);",
    ];
    let modes = [
        RenameMode::None,
        RenameMode::Mangle,
        RenameMode::Simple,
        RenameMode::Smart,
        RenameMode::Unique,
    ];
    for (name, place) in DEAD_PLACES.iter().chain(&LIVE_PLACES) {
        for used in uses {
            for rename in modes {
                let asked = Options {
                    rename,
                    rename_all: true,
                    ..options()
                };
                let output = ran(&program(place, used), asked);
                let text = output.code();
                assert!(
                    !shows_a_marker_or_a_name_made_from_it(text),
                    "{name}, {used}, {rename:?}: {text}"
                );
            }
        }
    }
}

#[test]
fn no_split_file_shows_a_marker() {
    for place in [DEAD_PLACES[0].1, LIVE_PLACES[0].1] {
        let own = program(place, USES[0]).replace("\nmain();\n", "\n");
        let source = own.replace("function main()", "\n// src/main.js\nfunction main()");
        let source = format!("// src/table.js\n{source}{SPLIT_TAIL}");
        let asked = Options {
            split_hoisted: true,
            split_assume_modules: true,
            ..options()
        };
        let files = every_file(&ran(&source, asked));
        assert!(files.len() > 2, "{files:?}");
        for text in files {
            assert!(!shows_a_marker_or_a_name_made_from_it(&text), "{text}");
        }
    }
}

struct Watching;

impl<'a> Pass<'a> for Watching {
    fn name(&self) -> &'static str {
        "watching"
    }

    fn enter_program(
        &mut self,
        node: &mut oxc_ast::ast::Program<'a>,
        _cx: &mut untwist_core::pass::Cx<'a, '_>,
    ) {
        let shown = untwist_core::print::pretty_codegen(node);
        assert!(!shown.contains(MARKER), "{shown}");
    }
}

fn watching(_alloc: &Allocator) -> Box<dyn Pass<'_> + '_> {
    Box::new(Watching)
}

#[test]
fn no_plugin_sees_a_marker() {
    let source = program(DEAD_PLACES[0].1, USES[0]);
    let mut plugins = Plugins::new();
    for stage in Stage::ALL {
        plugins.register(stage, watching);
    }
    let output = ran(
        &source,
        Options {
            plugins,
            ..options()
        },
    );
    assert!(output.panicked.is_empty(), "{}", output.code());
}
