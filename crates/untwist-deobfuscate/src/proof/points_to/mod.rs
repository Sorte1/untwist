mod calls;
mod expr;
mod generate;
mod model;
mod object;
mod query;
mod roots;
mod solve;
mod text;

use oxc_ast::ast::Program;
use oxc_semantic::Scoping;
use oxc_span::Span;
use rustc_hash::FxHashMap;
use std::cell::Cell;
use std::rc::Rc;

use super::aliased::AliasSite;
use generate::Gen;

pub const BUILTIN_ALIAS_BITS: &str = "inline-decoded-strings/builtin-alias-bits";

fn solved<'s>(
    program: &Program<'_>,
    scoping: &'s Scoping,
    (decoded, skip): (&'s FxHashMap<Span, Rc<str>>, &'s [Span]),
    (dump, shuffle): (bool, Option<u64>),
) -> Gen<'s> {
    let mut generator = Gen::new(program, scoping, decoded, skip);
    if dump {
        generator.dump = Some(Vec::new());
    }
    generator.run(program);
    generator.g.solve(shuffle);
    generator
}

thread_local! {
    static GAVE_UP: Cell<bool> = const { Cell::new(false) };
}

pub fn points_to_gave_up() -> bool {
    GAVE_UP.with(Cell::get)
}

pub(crate) fn restore_points_to_gave_up(gave_up: bool) {
    GAVE_UP.with(|cell| cell.set(gave_up));
}

pub fn forget_points_to_gave_up() {
    GAVE_UP.with(|gave_up| gave_up.set(false));
}

pub fn points_to_sites(
    program: &Program<'_>,
    scoping: &Scoping,
    decoded: &FxHashMap<Span, Rc<str>>,
    skip: &[Span],
) -> Vec<AliasSite> {
    let generator = solved(program, scoping, (decoded, skip), (false, None));
    if generator.g.exhausted() && !generator.g.out_of_time() {
        GAVE_UP.with(|gave_up| gave_up.set(true));
    }
    generator.sites()
}

#[doc(hidden)]
pub fn points_to_dump(
    program: &Program<'_>,
    scoping: &Scoping,
    decoded: &FxHashMap<Span, Rc<str>>,
    (within, shuffle): (Span, Option<u64>),
) -> String {
    let generator = solved(program, scoping, (decoded, &[]), (true, shuffle));
    let mut lines: Vec<(Span, String)> = Vec::new();
    for (span, node) in generator.dump.iter().flatten() {
        if span.start < within.start || span.end > within.end {
            continue;
        }
        let text = program
            .source_text
            .get(span.start as usize..span.end as usize)
            .unwrap_or("");
        let text: String = text.chars().take(60).collect();
        let set = generator.describe(*node).join(", ");
        lines.push((
            *span,
            format!("{}..{} {text} -> {{{set}}}", span.start, span.end),
        ));
    }
    lines.sort_by(|left, right| {
        (left.0.start, left.0.end, &left.1).cmp(&(right.0.start, right.0.end, &right.1))
    });
    lines.dedup();
    let mut out: Vec<String> = lines.into_iter().map(|(_, line)| line).collect();
    for site in generator.sites() {
        out.push(format!("site {}..{}", site.span().start, site.span().end));
    }
    if generator.g.exhausted() {
        out.push("exhausted".to_string());
    }
    out.join("\n")
}

#[cfg(test)]
mod review_tests;
#[cfg(test)]
mod scale_tests;
#[cfg(test)]
mod tests;
