use oxc_allocator::GetAllocator;
use oxc_ast::ast::*;
use oxc_ast_visit::{walk_js, VisitJs};
use oxc_semantic::Scoping;
use oxc_span::Span;
use untwist_core::ast_util::edit::StmtEdits;
use untwist_core::pass::{Cx, Interest, Pass};
use untwist_core::semantic::builtins::Reliance;
use untwist_core::semantic::{is_foreign_global, may_call_eval};

use super::names::{names, Names};
use super::refs::{inside, scan, unpatched_outside, Refs};
use super::tamper::{probe, removals as tamper_removals, Probe, NATIVE_MARK};
use super::templates::matches_self_defending;
use super::tokens::FIXED;

pub const PASS: &str = "remove-js-confuser-self-defending";

const MARK: &str = "RegExp(\"\\n\")";
const CFF_HINTS: [&str; 2] = ["2654435769", "0x9e3779b9"];

static SOURCE_TEXT: Reliance = Reliance {
    roots: &["RegExp", "Function", "Object", "String"],
    members: &[],
};

#[derive(Default)]
pub struct RemoveSelfDefending {
    settled: bool,
    seen: Option<(usize, usize, bool)>,
}

pub fn boxed<'a>() -> Box<dyn Pass<'a> + 'a> {
    Box::new(RemoveSelfDefending::default())
}

fn tested_function(statement: &ExpressionStatement<'_>) -> Option<Span> {
    let Expression::CallExpression(call) = statement.expression.without_parentheses() else {
        return None;
    };
    let Expression::FunctionExpression(outer) = call.callee.without_parentheses() else {
        return None;
    };
    let Some(Statement::VariableDeclaration(declaration)) = outer.body.as_ref()?.statements.first()
    else {
        return None;
    };
    match declaration.declarations.first()?.init.as_ref()? {
        Expression::FunctionExpression(tested) => Some(tested.span),
        _ => None,
    }
}

struct Find<'s> {
    source: &'s str,
    names: &'s Names,
    scoping: &'s Scoping,
    found: Vec<(Span, Span)>,
    probes: Vec<Probe>,
}

impl<'a> VisitJs<'a> for Find<'_> {
    fn visit_expression_statement(&mut self, it: &ExpressionStatement<'a>) {
        if let Some(found) = probe(it, self.scoping) {
            self.probes.push(found);
            return;
        }
        let text = self
            .source
            .get(it.span.start as usize..it.span.end as usize)
            .unwrap_or("");
        if text.contains(MARK) && matches_self_defending(self.source, it.span, self.names) {
            if let Some(tested) = tested_function(it) {
                self.found.push((it.span, tested));
                return;
            }
        }
        walk_js::walk_expression_statement(self, it);
    }
}

fn closed(refs: &Refs<'_>, scoping: &Scoping, region: Span) -> bool {
    refs.all
        .iter()
        .filter(|(r, _)| inside(region, r.span))
        .all(|(r, name)| match r.symbol {
            None => FIXED.contains(name) && !is_foreign_global(name),
            Some(symbol) => inside(region, scoping.symbol_span(symbol)),
        })
}

struct Found {
    checks: Vec<(Span, Span)>,
    probes: Vec<Probe>,
}

fn find(program: &Program<'_>, scoping: &Scoping) -> Found {
    let names = names(program, scoping);
    let mut find = Find {
        source: program.source_text,
        names: &names,
        scoping,
        found: Vec::new(),
        probes: Vec::new(),
    };
    find.visit_program(program);
    Found {
        checks: find.found,
        probes: find.probes,
    }
}

fn removable(
    program: &Program<'_>,
    (refs, scoping): (&Refs<'_>, &Scoping),
    found: Vec<(Span, Span)>,
    unsafe_lane: bool,
) -> Result<Vec<Span>, &'static str> {
    let skipped: Vec<Span> = found.iter().map(|(statement, _)| *statement).collect();
    if !unsafe_lane && !unpatched_outside(program, scoping, &SOURCE_TEXT, &skipped) {
        return Err(
            "the program may replace RegExp or Function.prototype.toString, which the check uses",
        );
    }
    let mut out = Vec::new();
    for (statement, tested) in found {
        let source = program
            .source_text
            .get(tested.start as usize..tested.end as usize)
            .unwrap_or("\n");
        if source.contains('\n') {
            return Err("a checked function's source text holds a newline, so the check would hang the input");
        }
        if !closed(refs, scoping, statement) {
            return Err("a check reads a name from outside");
        }
        out.push(statement);
    }
    Ok(out)
}

fn remove<'a>(program: &mut Program<'a>, cx: &mut Cx<'a, '_>, spans: &[Span]) -> usize {
    let mut removals = StmtEdits::new();
    for span in spans {
        removals.remove(*span);
    }
    let removed = removals.apply(program, cx.allocator(), cx.scoping_mut());
    cx.changed_by(removed);
    removed
}

fn remove_tamper<'a>(
    program: &mut Program<'a>,
    cx: &mut Cx<'a, '_>,
    refs: &Refs<'_>,
    probes: &[Probe],
) {
    let (spans, checkers) = tamper_removals(program, cx, refs, probes);
    let removed = remove(program, cx, &spans);
    if removed > 0 {
        cx.note(format!("{} js-confuser tamper protection probe(s) and {checkers} unused native-function check(s) removed: the probe only hangs strict code and this code is sloppy", removed - checkers), None);
    }
}

impl RemoveSelfDefending {
    fn marked(&mut self, text: &str) -> bool {
        let at = (text.as_ptr() as usize, text.len());
        match self.seen {
            Some((ptr, len, marked)) if (ptr, len) == at => marked,
            _ => {
                let marked = untwist_core::text::contains(text, MARK)
                    || untwist_core::text::contains(text, NATIVE_MARK);
                self.seen = Some((at.0, at.1, marked));
                marked
            }
        }
    }
}

impl<'a> Pass<'a> for RemoveSelfDefending {
    fn name(&self) -> &'static str {
        PASS
    }

    fn interest(&self) -> Interest {
        Interest::ENTER_PROGRAM
    }

    fn enter_program(&mut self, program: &mut Program<'a>, cx: &mut Cx<'a, '_>) {
        let text = program.source_text;
        if self.settled || !self.marked(text) {
            return;
        }
        let found = find(program, cx.scoping());
        let flattened = CFF_HINTS
            .iter()
            .any(|hint| untwist_core::text::contains(text, hint));
        self.settled = !found.checks.is_empty() || !found.probes.is_empty() || !flattened;
        if found.checks.is_empty() && found.probes.is_empty() {
            return;
        }
        let refs = scan(program, cx.scoping());
        if refs.has_with || may_call_eval(cx.scoping()) {
            cx.note(
                "js-confuser locks kept: the program has a with statement or may call eval",
                None,
            );
            return;
        }
        if !found.probes.is_empty() {
            remove_tamper(program, cx, &refs, &found.probes);
        }
        if found.checks.is_empty() {
            return;
        }
        let refs = scan(program, cx.scoping());
        let lane = cx.opts.unsafe_transforms;
        match removable(program, (&refs, cx.scoping()), found.checks, lane) {
            Ok(spans) => {
                let removed = remove(program, cx, &spans);
                cx.note(format!("{removed} js-confuser self-defending check(s) removed: each checked function's source text holds no newline, so the check never fires on the input"), None);
            }
            Err(reason) => cx.note(
                format!("js-confuser self-defending checks kept: {reason}"),
                None,
            ),
        }
    }
}
