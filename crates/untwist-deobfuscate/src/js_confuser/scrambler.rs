use oxc_allocator::Vec as AVec;
use oxc_ast::ast::*;
use oxc_ast::builder::AstBuilder;
use oxc_ast_visit::{walk_js, VisitJs};
use oxc_ast_visit::{walk_mut, VisitMut};
use oxc_semantic::Scoping;
use oxc_span::{GetSpan, Span};
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};
use untwist_core::pass::Cx;
use untwist_core::semantic::{build_scoping, has_module_syntax};

use super::names::names;
use super::refs::{names_observed, shared_elsewhere};
use crate::calls::agnostic::{global_reach, ReachWatch};

const HINTS: [&str; 2] = ["=function(){}", "= function () {}"];

struct Calls<'s> {
    scoping: &'s Scoping,
    noops: &'s FxHashSet<SymbolId>,
    found: Vec<(Span, SymbolId, Span)>,
    listed: FxHashSet<Span>,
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
        let reference = self.scoping.get_reference(callee.reference_id.get()?);
        if crate::call_checks::is_under_with(self.scoping, reference.scope_id()) {
            return None;
        }
        let symbol = reference.symbol_id()?;
        self.noops
            .contains(&symbol)
            .then_some((symbol, callee.span))
    }
}

impl<'a> VisitJs<'a> for Calls<'_> {
    fn visit_statements(&mut self, it: &oxc_allocator::Vec<'a, Statement<'a>>) {
        self.listed.extend(it.iter().map(GetSpan::span));
        walk_js::walk_statements(self, it);
    }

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

fn self_redefinition_hint(source: &str, hint: &str) -> bool {
    untwist_core::text::positions(source, hint).any(|at| {
        let before = source[..at].trim_end();
        let name = before
            .rfind(|c: char| !(c.is_alphanumeric() || c == '_' || c == '$'))
            .map_or(0, |i| {
                i + before[i..].chars().next().map_or(1, char::len_utf8)
            });
        name < before.len() && before[..name].trim_end().ends_with('{')
    })
}

fn analyse(
    program: &Program<'_>,
    scoping: &Scoping,
    (unsafe_lane, nested_root): (bool, bool),
) -> Option<Plan> {
    if has_module_syntax(program)
        || !HINTS
            .iter()
            .any(|hint| self_redefinition_hint(program.source_text, hint))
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
        listed: FxHashSet::default(),
        declarations: FxHashMap::default(),
        redefining: FxHashSet::default(),
    };
    calls.visit_program(program);
    let redefining = std::mem::take(&mut calls.redefining);
    let listed = std::mem::take(&mut calls.listed);
    calls
        .found
        .retain(|(span, symbol, _)| redefining.contains(symbol) && listed.contains(span));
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
    let root = scoping.root_scope_id();
    let global: Vec<SymbolId> = symbols
        .iter()
        .copied()
        .filter(|s| scoping.symbol_scope_id(*s) == root)
        .collect();
    let watched: Vec<&str> = global.iter().map(|s| scoping.symbol_name(*s)).collect();
    let watch = ReachWatch {
        names: &watched,
        props: &watched,
        fns: &global,
        observe: true,
    };
    let reach = global_reach(program, scoping, (None, &[]), watch);
    if !unsafe_lane
        && !global.is_empty()
        && (reach.reach.is_some() || reach.reach_by_code.is_some() || names_observed(&reach))
    {
        return skip("js-confuser scrambler calls kept: code may reach the no-op function through the global object or code text");
    }
    let declarations = symbols
        .iter()
        .filter_map(|symbol| {
            let declaration = *calls.declarations.get(symbol)?;
            only_called(*symbol, scoping, &calls.found).then_some(declaration)
        })
        .collect();
    Some(Plan {
        calls: calls.found.iter().map(|(span, _, _)| *span).collect(),
        declarations,
        note: None,
    })
}

struct Splice<'k, 'a> {
    calls: &'k FxHashSet<Span>,
    declarations: &'k FxHashSet<Span>,
    builder: &'k AstBuilder<'a>,
    replaced: usize,
    removed: usize,
}

impl<'a> Splice<'_, 'a> {
    fn arguments(&mut self, statement: Statement<'a>, out: &mut AVec<'a, Statement<'a>>) {
        let Statement::ExpressionStatement(statement) = statement else {
            return;
        };
        let Expression::CallExpression(call) = statement.unbox().expression.into_inner_expression()
        else {
            return;
        };
        self.replaced += 1;
        for argument in call.unbox().arguments {
            let expression = argument.into_expression();
            out.push(Statement::new_expression_statement(
                expression.span(),
                expression,
                self.builder,
            ));
        }
    }
}

impl<'a> VisitMut<'a> for Splice<'_, 'a> {
    fn visit_statements(&mut self, it: &mut AVec<'a, Statement<'a>>) {
        walk_mut::walk_statements(self, it);
        let hits = it.iter().any(|statement| {
            self.calls.contains(&statement.span()) || self.declarations.contains(&statement.span())
        });
        if !hits {
            return;
        }
        let taken: Vec<Statement<'a>> = it.drain(..).collect();
        for statement in taken {
            let span = statement.span();
            if self.declarations.contains(&span)
                && matches!(statement, Statement::FunctionDeclaration(_))
            {
                self.removed += 1;
                continue;
            }
            match self.calls.contains(&span)
                && matches!(statement, Statement::ExpressionStatement(_))
            {
                true => self.arguments(statement, it),
                false => it.push(statement),
            }
        }
    }
}

fn apply<'a>(plan: &Plan, program: &mut Program<'a>, cx: &mut Cx<'a, '_>) -> usize {
    let calls: FxHashSet<Span> = plan.calls.iter().copied().collect();
    let declarations: FxHashSet<Span> = plan.declarations.iter().copied().collect();
    let mut splice = Splice {
        calls: &calls,
        declarations: &declarations,
        builder: cx.ast(),
        replaced: 0,
        removed: 0,
    };
    splice.visit_program(program);
    let applied = splice.replaced + splice.removed;
    if applied > 0 {
        *cx.scoping_mut() = build_scoping(program).scoping;
        cx.binding_moved();
    }
    applied
}

pub(in crate::js_confuser) fn unscramble<'a>(program: &mut Program<'a>, cx: &mut Cx<'a, '_>) {
    let Some(plan) = analyse(
        program,
        cx.scoping(),
        (cx.opts.unsafe_transforms, cx.opts.nested_root),
    ) else {
        return;
    };
    if let Some(note) = plan.note {
        cx.progress(note.to_string(), None);
        return;
    }
    let applied = apply(&plan, program, cx);
    cx.changed_by(applied);
}

#[cfg(test)]
mod tests {
    use super::{self_redefinition_hint, HINTS};

    #[test]
    fn only_a_name_set_to_an_empty_function_first_in_a_body_hints_at_the_scrambler() {
        assert!(self_redefinition_hint(
            "function f(){f=function(){}}",
            HINTS[0]
        ));
        assert!(self_redefinition_hint(
            "function f() {\n  f = function () {};\n}",
            HINTS[1]
        ));
        assert!(!self_redefinition_hint(
            "a.prototype.b=function(){}",
            HINTS[0]
        ));
        assert!(!self_redefinition_hint("var x=function(){}", HINTS[0]));
        assert!(!self_redefinition_hint("=function(){}", HINTS[0]));
    }
}
