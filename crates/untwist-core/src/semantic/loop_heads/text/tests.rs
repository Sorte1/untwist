use super::may_hold_valued_head;
use crate::parse::parse_with;
use crate::semantic::loop_heads::Heads;
use crate::visit_js::VisitJs;
use oxc_allocator::Allocator;
use oxc_span::SourceType;

const GAPS: [&str; 16] = [
    " ",
    "\t\u{b}\u{c}",
    "\n",
    "\r\n",
    "\u{a0}",
    "\u{feff}",
    "\u{2003}",
    "\u{2028}",
    "\u{2029}",
    "/**/",
    "/* ; ) in \" */",
    "/* \n */",
    "// ; ) in '\n",
    "// ;\u{2028}",
    "<!-- ; ) {\n",
    "\n--> ; ) `\n",
];

const VALUES: [&str; 24] = [
    "1",
    "(1)",
    "';'",
    "\") ;\"",
    "`; ${'}'} ;`",
    "`in`",
    "/[;)]/",
    "/ in /g",
    "{ a: 1 }",
    "function () { a; }",
    "() => { a; }",
    "class { a; }",
    "[1, (2), [3]]",
    "f(1)[2]",
    "a.in",
    "in_ + $in",
    "a ? b : c",
    "a < b",
    "a /* ; */",
    "a / b",
    "-1",
    "a == b",
    "\\u0061",
    "\u{e9}",
];

const NAMES: [&str; 7] = ["k", "\\u006b", "\\u{6b}", "\u{e9}", "\u{e9}in", "in_", "$"];

const PLACES: [&str; 14] = [
    "@",
    "a: @",
    "a: b: @",
    "if (a) @",
    "if (a) ; else @",
    "do @ while (0);",
    "while (0) @",
    "for (;;) @",
    "for (var i = 0; i < 1; i++) @",
    "for (var j in o) @",
    "switch (a) { case 1: @ }",
    "try { @ } catch (e) {}",
    "function f() { @ }",
    "(() => { @ })();",
];

fn has_a_valued_head(source: &str, kind: SourceType) -> bool {
    let alloc = Allocator::default();
    let parsed = parse_with(&alloc, source, kind);
    if !parsed.diagnostics.is_empty() {
        return false;
    }
    let mut heads = Heads::default();
    heads.visit_program(&parsed.program);
    heads.found
}

fn missed(sources: &[String]) -> (usize, Vec<&String>) {
    let held: Vec<&String> = sources
        .iter()
        .filter(|source| has_a_valued_head(source, SourceType::script()))
        .collect();
    let missed = held
        .iter()
        .filter(|source| !may_hold_valued_head(source))
        .copied()
        .collect();
    (held.len(), missed)
}

#[test]
fn no_head_the_parser_sees_is_missed_whatever_stands_between_its_parts() {
    let mut sources = Vec::new();
    for value in VALUES {
        for name in NAMES {
            for gap in GAPS {
                for slot in 0..7 {
                    let gaps: [&str; 7] = std::array::from_fn(|at| {
                        if at == slot {
                            gap
                        } else if at == 3 || at >= 5 {
                            " "
                        } else {
                            ""
                        }
                    });
                    let [a, b, c, d, e, f, g] = gaps;
                    sources.push(format!("for{a}({b}var{d}{name}{c}={e}{value}{f}in{g}o);"));
                }
            }
        }
    }
    let (held, missed) = missed(&sources);
    assert!(held * 10 > sources.len() * 9, "{held} of {}", sources.len());
    assert!(missed.is_empty(), "{:?}", &missed[..missed.len().min(20)]);
}

#[test]
fn no_head_is_missed_wherever_the_loop_stands() {
    let sources: Vec<String> = PLACES
        .iter()
        .flat_map(|place| {
            VALUES
                .iter()
                .map(|value| place.replace('@', &format!("for (var k = {value} in o);")))
        })
        .collect();
    let (held, missed) = missed(&sources);
    assert_eq!(held, sources.len());
    assert!(missed.is_empty(), "{missed:?}");
}

#[test]
fn a_loop_after_misleading_text_is_still_seen() {
    let texts = [
        "'for (';",
        "\"for (var i = 0;\";",
        "`for (${`for (var`}`;",
        "/for (var/;",
        "// for (\n",
        "/* for (var a = */",
        "<!-- for (\n",
        "x.for (y);",
        "var form = 1;",
        "for (;;) break;",
        "for (var a of []) ;",
        "for (var i = 0; ; ) break;",
    ];
    let sources: Vec<String> = texts
        .iter()
        .map(|text| format!("{text} for (var k = 1 in o);"))
        .collect();
    let (held, missed) = missed(&sources);
    assert_eq!(held, sources.len());
    assert!(missed.is_empty(), "{missed:?}");
}

#[test]
fn a_loop_beside_jsx_text_is_still_seen() {
    let sources = [
        "var a = <p>for (var i = 0;</p>; for (var k = 1 in o);",
        "var a = <p>it's {function () { for (var k = 1 in o); }} for (</p>;",
        "var a = <p b=\"for (\">{() => { for (var k = <i>;</i> in o); }}</p>;",
        "for (var k = <>)</> in o);",
        "for (var k = <i a={1}>it's ; )</i> in o);",
    ];
    for source in sources {
        assert!(has_a_valued_head(source, SourceType::jsx()), "{source}");
        assert!(may_hold_valued_head(source), "{source}");
    }
}

#[test]
fn ordinary_loops_do_not_count() {
    let counted: Vec<_> = [
        "for (var i = 0; i < 3; i++);",
        "for (var i = 0, n = min.length; i in o; i++);",
        "for (var i = f(a, [b]); ; ) c in d;",
        "for (var k in o) k = 1 in o;",
        "for (var [k] of o) k = 1;",
        "for (var { k } of o) k = 1;",
        "for await (var k of o) k = 1 in o;",
        "for (k in o) k = 1 in o;",
        "for (let k in o);",
        "'for (var k = 1; k in o;)';",
        "x.for(1); form(var_ = 1);",
    ]
    .into_iter()
    .filter(|source| may_hold_valued_head(source))
    .collect();
    assert!(counted.is_empty(), "{counted:?}");
}
