use oxc_allocator::{CloneIn, GetAllocator};
use oxc_ast::ast::*;
use oxc_ast_visit::{walk_js, VisitJs};
use oxc_semantic::Scoping;
use oxc_span::{GetSpan, Span};
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};
use untwist_core::ast_util::edit::StmtEdits;
use untwist_core::pass::Cx;
use untwist_core::semantic::{build_scoping, has_module_syntax};

use super::names::names;
use super::refs::{names_observed, shared_elsewhere};
use crate::calls::agnostic::{global_reach, ReachWatch};

const HINTS: [&str; 2] = ["function(){}", "function () {}"];

struct Calls<'s> {
    scoping: &'s Scoping,
    noops: &'s FxHashSet<SymbolId>,
    found: Vec<(Span, SymbolId, Span)>,
    declarations: FxHashMap<SymbolId, Span>,
    redefining: FxHashSet<SymbolId>,
}

impl Calls<'_> {
    fn noop_call(&self, statement: &ExpressionStatement<'_>) -> Option<(SymbolId, Span)> {
        let Expression::CallExpression(call) = statement.expression.without_parentheses() else {
            return None;
        };
        if call.optional || call.arguments.iter().any(Argument::is_spread) {
            return None;
        }
        let Expression::Identifier(callee) = call.callee.without_parentheses() else {
            return None;
        };
        let symbol = self
            .scoping
            .get_reference(callee.reference_id.get()?)
            .symbol_id()?;
        self.noops
            .contains(&symbol)
            .then_some((symbol, callee.span))
    }
}

impl<'a> VisitJs<'a> for Calls<'_> {
    fn visit_expression_statement(&mut self, it: &ExpressionStatement<'a>) {
        if let Some((symbol, callee)) = self.noop_call(it) {
            self.found.push((it.span, symbol, callee));
        }
        walk_js::walk_expression_statement(self, it);
    }

    fn visit_function(&mut self, it: &Function<'a>, flags: oxc_syntax::scope::ScopeFlags) {
        if let Some(symbol) = it.id.as_ref().and_then(|id| id.symbol_id.get()) {
            if self.noops.contains(&symbol) {
                self.declarations.insert(symbol, it.span);
                if it.body.as_ref().is_some_and(|b| !b.statements.is_empty()) {
                    self.redefining.insert(symbol);
                }
            }
        }
        walk_js::walk_function(self, it, flags);
    }
}

struct Plan {
    calls: Vec<Span>,
    declarations: Vec<Span>,
    note: Option<&'static str>,
}

fn only_called(symbol: SymbolId, scoping: &Scoping, calls: &[(Span, SymbolId, Span)]) -> bool {
    let called = calls.iter().filter(|(_, s, _)| *s == symbol).count();
    let reads = scoping
        .get_resolved_reference_ids(symbol)
        .iter()
        .filter(|id| !scoping.get_reference(**id).is_write())
        .count();
    reads == called
}

fn analyse(
    program: &Program<'_>,
    scoping: &Scoping,
    (unsafe_lane, nested_root): (bool, bool),
) -> Option<Plan> {
    if has_module_syntax(program)
        || !HINTS
            .iter()
            .any(|hint| untwist_core::text::contains(program.source_text, hint))
    {
        return None;
    }
    let noops = names(program, scoping).noops();
    if noops.is_empty() {
        return None;
    }
    let mut calls = Calls {
        scoping,
        noops: &noops,
        found: Vec::new(),
        declarations: FxHashMap::default(),
        redefining: FxHashSet::default(),
    };
    calls.visit_program(program);
    let redefining = std::mem::take(&mut calls.redefining);
    calls
        .found
        .retain(|(_, symbol, _)| redefining.contains(symbol));
    if calls.found.is_empty() {
        return None;
    }
    let symbols: Vec<SymbolId> = calls
        .found
        .iter()
        .map(|(_, s, _)| *s)
        .collect::<FxHashSet<_>>()
        .into_iter()
        .collect();
    let skip = |note| {
        Some(Plan {
            calls: Vec::new(),
            declarations: Vec::new(),
            note: Some(note),
        })
    };
    if shared_elsewhere(program, scoping, nested_root, &symbols) {
        return skip("js-confuser scrambler calls kept: another input names the no-op function");
    }
    let watched: Vec<&str> = symbols.iter().map(|s| scoping.symbol_name(*s)).collect();
    let watch = ReachWatch {
        names: &watched,
        props: &watched,
        fns: &symbols,
        observe: true,
    };
    let reach = global_reach(program, scoping, (None, &[]), watch);
    if !unsafe_lane
        && (reach.reach.is_some() || reach.reach_by_code.is_some() || names_observed(&reach))
    {
        return skip("js-confuser scrambler calls kept: code may reach the no-op function through the global object or code text");
    }
    let inner: Vec<(Span, SymbolId, Span)> = calls
        .found
        .iter()
        .filter(|(span, _, _)| {
            !calls.found.iter().any(|(other, _, _)| {
                other != span && span.start <= other.start && other.end <= span.end
            })
        })
        .copied()
        .collect();
    let complete = inner.len() == calls.found.len();
    let declarations = symbols
        .iter()
        .filter(|_| complete)
        .filter_map(|symbol| {
            let declaration = *calls.declarations.get(symbol)?;
            only_called(*symbol, scoping, &calls.found).then_some(declaration)
        })
        .collect();
    Some(Plan {
        calls: inner.iter().map(|(span, _, _)| *span).collect(),
        declarations,
        note: None,
    })
}

fn replacements<'a>(
    program: &Program<'a>,
    calls: &FxHashSet<Span>,
    cx: &Cx<'a, '_>,
) -> Vec<(Span, Vec<Statement<'a>>)> {
    struct Find<'k, 'a, 'c> {
        calls: &'k FxHashSet<Span>,
        cx: &'k Cx<'a, 'c>,
        out: Vec<(Span, Vec<Statement<'a>>)>,
    }
    impl<'a> VisitJs<'a> for Find<'_, 'a, '_> {
        fn visit_expression_statement(&mut self, it: &ExpressionStatement<'a>) {
            if self.calls.contains(&it.span) {
                if let Expression::CallExpression(call) = it.expression.without_parentheses() {
                    let ast = self.cx.ast();
                    let statements = call
                        .arguments
                        .iter()
                        .filter_map(Argument::as_expression)
                        .map(|arg| {
                            Statement::new_expression_statement(
                                arg.span(),
                                arg.clone_in(self.cx.allocator()),
                                ast,
                            )
                        })
                        .collect();
                    self.out.push((it.span, statements));
                }
            }
            walk_js::walk_expression_statement(self, it);
        }
    }
    let mut find = Find {
        calls,
        cx,
        out: Vec::new(),
    };
    find.visit_program(program);
    find.out
}

fn apply<'a>(plan: &Plan, program: &mut Program<'a>, cx: &mut Cx<'a, '_>) -> usize {
    let calls: FxHashSet<Span> = plan.calls.iter().copied().collect();
    let mut edits = StmtEdits::new();
    for (span, statements) in replacements(program, &calls, cx) {
        if !edits.replace(span, statements) {
            return 0;
        }
    }
    for span in &plan.declarations {
        edits.remove(*span);
    }
    let applied = edits.apply(program, cx.allocator(), cx.scoping_mut());
    if applied > 0 {
        *cx.scoping_mut() = build_scoping(program).scoping;
        cx.binding_moved();
    }
    applied
}

const ROUNDS: usize = 16;

pub(in crate::js_confuser) fn unscramble<'a>(program: &mut Program<'a>, cx: &mut Cx<'a, '_>) {
    for _ in 0..ROUNDS {
        let Some(plan) = analyse(
            program,
            cx.scoping(),
            (cx.opts.unsafe_transforms, cx.opts.nested_root),
        ) else {
            return;
        };
        if let Some(note) = plan.note {
            cx.note(note.to_string(), None);
            return;
        }
        let applied = apply(&plan, program, cx);
        cx.changed_by(applied);
        if applied == 0 || !plan.declarations.is_empty() {
            return;
        }
    }
}
