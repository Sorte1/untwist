use std::cell::Cell;
use std::fmt::Write as _;
use std::fs::OpenOptions;
use std::io::Write as _;
#[cfg(not(target_arch = "wasm32"))]
use std::sync::OnceLock;
use std::time::Duration;

use super::PassGroup;

const TRACE_VAR: &str = "UNTWIST_PASS_TRACE";

thread_local! {
    static SEQUENCE: Cell<u64> = const { Cell::new(0) };
}

#[cfg(not(target_arch = "wasm32"))]
fn trace_path() -> Option<&'static str> {
    static PATH: OnceLock<Option<String>> = OnceLock::new();
    PATH.get_or_init(read_path).as_deref()
}

#[cfg(not(target_arch = "wasm32"))]
fn read_path() -> Option<String> {
    std::env::var(TRACE_VAR)
        .ok()
        .filter(|path| !path.is_empty())
}

#[cfg(target_arch = "wasm32")]
fn trace_path() -> Option<&'static str> {
    None
}

pub fn tracing() -> bool {
    trace_path().is_some()
}

pub struct Traversed {
    pub kind: &'static str,
    pub edits_before: u64,
    pub elapsed: Duration,
}

fn next_sequence() -> u64 {
    SEQUENCE.with(|seq| {
        let next = seq.get() + 1;
        seq.set(next);
        next
    })
}

fn group_label(group: &PassGroup<'_>) -> String {
    let names = group.pass_names();
    let first = names.first().copied().unwrap_or("empty");
    format!("{first}+{}", names.len())
}

fn lines(group: &PassGroup<'_>, run: &Traversed) -> String {
    let seq = next_sequence();
    let label = group_label(group);
    let head = format!(
        "{seq}\t{}\t{label}\t{}\t{}",
        run.kind,
        run.edits_before,
        run.elapsed.as_nanos()
    );
    let mut out = String::new();
    for ((name, changes), (_, prescan)) in group
        .per_pass_changes()
        .into_iter()
        .zip(group.per_pass_elapsed())
    {
        let _ = writeln!(out, "{head}\t{name}\t{changes}\t{}", prescan.as_nanos());
    }
    out
}

pub fn record_traversal(group: &PassGroup<'_>, run: Traversed) {
    let Some(path) = trace_path() else {
        return;
    };
    let text = lines(group, &run);
    let written = OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .and_then(|mut file| file.write_all(text.as_bytes()));
    if let Err(error) = written {
        eprintln!("{TRACE_VAR}: cannot write {path}: {error}");
    }
}

#[cfg(test)]
mod tests {
    use super::{lines, Traversed};
    use crate::parse::parse_program;
    use crate::pass::{run_once, Cx, Pass, PassGroup, PassOptions};
    use crate::semantic::build_scoping;
    use oxc_allocator::Allocator;
    use oxc_ast::ast::{Expression, NumberBase};
    use oxc_span::GetSpan;
    use std::time::Duration;

    struct BumpNumbers;

    impl<'a> Pass<'a> for BumpNumbers {
        fn name(&self) -> &'static str {
            "bump-numbers"
        }

        fn exit_expression(&mut self, expr: &mut Expression<'a>, cx: &mut Cx<'a, '_>) {
            let Expression::NumericLiteral(literal) = &*expr else {
                return;
            };
            let value = literal.value + 1.0;
            let span = expr.span();
            *expr = Expression::new_numeric_literal(span, value, None, NumberBase::Decimal, &*cx);
            cx.changed();
        }
    }

    struct Idle;

    impl<'a> Pass<'a> for Idle {
        fn name(&self) -> &'static str {
            "idle"
        }
    }

    fn traversed() -> Traversed {
        Traversed {
            kind: "once",
            edits_before: 7,
            elapsed: Duration::from_nanos(11),
        }
    }

    #[test]
    fn each_pass_gets_one_line_with_its_changes() {
        let alloc = Allocator::default();
        let mut parsed = parse_program(&alloc, "var x = 1, y = 2;");
        let sem = build_scoping(&parsed.program);
        let passes: Vec<Box<dyn Pass<'_>>> = vec![Box::new(BumpNumbers), Box::new(Idle)];
        let mut group = PassGroup::new(passes, PassOptions::default());
        run_once(&alloc, &mut parsed.program, sem, &mut group);
        let text = lines(&group, &traversed());
        let rows: Vec<Vec<&str>> = text
            .lines()
            .map(|line| line.split('\t').collect())
            .collect();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0][1..5], ["once", "bump-numbers+2", "7", "11"]);
        assert_eq!(rows[0][5..7], ["bump-numbers", "2"]);
        assert_eq!(rows[1][5..7], ["idle", "0"]);
    }

    #[test]
    fn an_empty_group_writes_no_lines() {
        let group = PassGroup::new(Vec::new(), PassOptions::default());
        assert_eq!(lines(&group, &traversed()), "");
    }
}
