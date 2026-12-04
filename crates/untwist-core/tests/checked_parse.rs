use std::path::{Path, PathBuf};

use oxc_allocator::Allocator;
use oxc_semantic::SemanticBuilder;
use untwist_core::parse::{
    early_errors, has_error, parse_named_module, parse_named_module_checked, parse_named_script,
    parse_named_script_checked, parse_program, parse_program_checked, parse_with,
    parse_with_checked, Early, Parsed, SourceType,
};

const LARGEST_FIXTURE: u64 = 64 * 1024;

const SOURCES: &[&str] = &[
    "(a): b;",
    "({a}) = 1;",
    "([a]) = 1;",
    "(a) = 1;",
    "((a)) = function () {};",
    "(a) = () => 1;",
    "(a) ||= function () {};",
    "({ b: (c) } = d);",
    "[(a)] = b;",
    "({a = (1)} = b);",
    "(a, b) => a;",
    "(async (x) => x)();",
    "('use strict'); with (a) {}",
    "'use strict'; (a) = 1;",
    "(function () { 'use strict'; })();",
    "new (a().b)();",
    "(a?.b).c;",
    "(a?.b)();",
    "delete (x);",
    "'use strict'; delete (x);",
    "(x) => (y);",
    "for ((a) in b);",
    "for ((a).b of c);",
    "a = (b, c);",
    "(/re/g).test(s);",
    "`${(a)}`;",
    "(class { m() { return (super.x); } });",
    "label: for (;;) { (b); break label; }",
    "var f = (function g() {});",
    "if ((a)) {}",
    "x = ((1 + 2) * (3));",
    "export default (function () {});",
    "await (x);",
    "import('a').then((m) => m);",
    "(<div>{(a)}</div>);",
    "function f() { return (arguments); }",
    "({ async *[(k)]() {} });",
    "let let = 1;",
    "'use strict'; var eval = (1);",
    "{ function f() {} var f; }",
    "if (a) function g() {}",
    "try {} catch (e) { var e = (1); }",
    "class A { #x; m() { return (#x in this); } }",
    "a\n++b",
    "return (1);",
];

fn early_summary(early: Early) -> String {
    match early {
        Early::Clean => "clean".to_string(),
        Early::SyntaxError(found) => format!("syntax {found:?}"),
        Early::ReadByNode(found) => format!("node {found:?}"),
        Early::UnmodelledAnnexB(spans) => format!("annex-b {spans:?}"),
    }
}

fn built(parsed: &Parsed<'_>) -> String {
    let _ = SemanticBuilder::new().build(&parsed.program);
    format!("{:?}", parsed.program)
}

fn assert_same(plain: Parsed<'_>, mut checked: Parsed<'_>, label: &str) {
    assert_eq!(plain.source_type, checked.source_type, "{label}");
    assert_eq!(
        format!("{:?}", plain.diagnostics),
        format!("{:?}", checked.diagnostics),
        "{label}"
    );
    if has_error(&plain.diagnostics) {
        return;
    }
    assert_eq!(
        early_summary(early_errors(&plain.program)),
        early_summary(checked.take_early()),
        "{label}"
    );
    assert!(
        built(&plain) == built(&checked),
        "{label}: the trees differ"
    );
}

fn compare_program(source: &str, label: &str) {
    let (plain_alloc, checked_alloc) = (Allocator::default(), Allocator::default());
    let plain = parse_program(&plain_alloc, source);
    let checked = parse_program_checked(&checked_alloc, source);
    assert_same(plain, checked, label);
}

fn fixtures(dir: &Path, found: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for path in entries.filter_map(Result::ok).map(|entry| entry.path()) {
        if path.is_dir() {
            fixtures(&path, found);
            continue;
        }
        let small = path
            .metadata()
            .is_ok_and(|meta| meta.len() <= LARGEST_FIXTURE);
        let script = path
            .extension()
            .is_some_and(|ext| ext == "js" || ext == "cjs" || ext == "mjs");
        if small && script {
            found.push(path);
        }
    }
}

#[test]
fn checked_parse_matches_the_plain_parse_and_its_early_errors() {
    for source in SOURCES {
        compare_program(source, source);
    }
}

#[test]
fn checked_named_and_goal_parses_match_the_plain_ones() {
    for source in SOURCES {
        let allocs = [Allocator::default(), Allocator::default()];
        let plain = parse_named_script(&allocs[0], source);
        assert_same(
            plain,
            parse_named_script_checked(&allocs[1], source),
            source,
        );
        let allocs = [Allocator::default(), Allocator::default()];
        let plain = parse_named_module(&allocs[0], source);
        assert_same(
            plain,
            parse_named_module_checked(&allocs[1], source),
            source,
        );
        let allocs = [Allocator::default(), Allocator::default()];
        let plain = parse_with(&allocs[0], source, SourceType::script());
        let checked = parse_with_checked(&allocs[1], source, SourceType::script());
        assert_same(plain, checked, source);
    }
}

#[test]
fn checked_parse_matches_the_plain_parse_on_every_small_fixture() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
    let mut found = Vec::new();
    fixtures(&root, &mut found);
    assert!(found.len() > 1000, "found {} fixtures", found.len());
    for path in found {
        let Ok(source) = std::fs::read_to_string(&path) else {
            continue;
        };
        compare_program(&source, &path.display().to_string());
    }
}
