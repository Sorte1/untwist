use oxc_ast::ast::*;
use oxc_ast_visit::{walk_js, VisitJs};
use oxc_semantic::Scoping;
use oxc_syntax::operator::AssignmentOperator;
use oxc_syntax::reference::ReferenceId;
use oxc_syntax::scope::{ScopeFlags, ScopeId};
use oxc_syntax::symbol::SymbolId;
use rustc_hash::FxHashMap;

use super::super::controller::{chosen_function, handed_out_params, is_a_target_of, Forwarded};
use super::Printed;

const READER_PARAMS: usize = 2;

pub(super) fn handed_out_guarded(value: &Expression<'_>, printed: Printed<'_>) -> bool {
    judge_handed_out(value, printed, None).guarded
}

struct Verdict {
    guarded: bool,
    skipped_free_flag: bool,
}

fn judge_handed_out(
    value: &Expression<'_>,
    printed: Printed<'_>,
    scoping: Option<&Scoping>,
) -> Verdict {
    let mut handed = HandedOut {
        printed,
        scoping,
        skipped_free_flag: false,
        open: Vec::new(),
        seen: false,
        broken: false,
    };
    crate::visit_js::VisitJs::visit_expression(&mut handed, value);
    Verdict {
        guarded: handed.seen && !handed.broken,
        skipped_free_flag: handed.skipped_free_flag,
    }
}

fn never_set(flag: &Expression<'_>, scoping: &Scoping) -> bool {
    let Expression::Identifier(flag) = flag.without_parentheses() else {
        return false;
    };
    let unresolved = flag
        .reference_id
        .get()
        .is_some_and(|id| scoping.get_reference(id).symbol_id().is_none());
    unresolved
        && scoping
            .root_unresolved_references()
            .get(flag.name.as_str())
            .is_some_and(|references| {
                references
                    .iter()
                    .all(|id| !scoping.get_reference(*id).is_write())
            })
}

struct HandedOut<'a, 't> {
    printed: Printed<'t>,
    scoping: Option<&'t Scoping>,
    skipped_free_flag: bool,
    open: Vec<Forwarded<'a>>,
    seen: bool,
    broken: bool,
}

impl<'a> crate::visit_js::VisitJs<'a> for HandedOut<'a, '_> {
    crate::hooks!(visit_function, visit_conditional_expression);

    fn visit_function(&mut self, it: &Function<'a>, flags: ScopeFlags) {
        self.broken |= !self.printed.on_one_line(it.span)
            && self.open.iter().any(|params| is_a_target_of(it, params));
        let params = (it.params.items.len() == READER_PARAMS)
            .then(|| handed_out_params(it))
            .flatten();
        let outer = self.open.len();
        self.seen |= params.is_some();
        self.open.extend(params);
        crate::visit_js::walk_js::walk_function(self, it, flags);
        self.open.truncate(outer);
    }

    fn visit_conditional_expression(&mut self, it: &ConditionalExpression<'a>) {
        let across =
            chosen_function(it).is_some_and(|target| !self.printed.on_one_line(target.span));
        let free = across
            && self
                .scoping
                .is_some_and(|scoping| never_set(&it.test, scoping));
        self.skipped_free_flag |= free;
        self.broken |= across && !free;
        crate::visit_js::walk_js::walk_conditional_expression(self, it);
    }
}

#[derive(Default)]
struct Definitions {
    values: u32,
    assigned: usize,
    guarded: bool,
    skipped_free_flag: bool,
    poisoned: bool,
}

struct Targets<'s, 't> {
    scoping: &'s Scoping,
    printed: Printed<'t>,
    wanted: FxHashMap<SymbolId, Definitions>,
    evals: Vec<DirectEval>,
}

const EVAL: &str = "eval";

fn with_scopes(scoping: &Scoping) -> bool {
    scoping
        .scope_descendants_from_root()
        .any(|scope| scoping.scope_flags(scope).contains(ScopeFlags::With))
}

fn eval_text(call: &CallExpression<'_>, scoping: &Scoping) -> Option<DirectEval> {
    let Expression::Identifier(callee) = call.callee.without_parentheses() else {
        return None;
    };
    if callee.name != EVAL {
        return None;
    }
    let reference = callee
        .reference_id
        .get()
        .map(|id| scoping.get_reference(id));
    let scope = reference.map(|reference| reference.scope_id());
    let text = match call.arguments.as_slice() {
        [Argument::StringLiteral(text)] => text
            .value
            .as_str()
            .filter(|text| !text.contains('\\'))
            .map(str::to_string),
        _ => None,
    };
    Some(DirectEval { text, scope })
}

struct DirectEval {
    text: Option<String>,
    scope: Option<ScopeId>,
}

impl DirectEval {
    fn may_write(&self, scoping: &Scoping, symbol: SymbolId) -> bool {
        if scoping.symbol_flags(symbol).is_const_variable() {
            return false;
        }
        let spelled = self
            .text
            .as_deref()
            .is_none_or(|text| text.contains(scoping.symbol_name(symbol)));
        let inside = self.scope.is_none_or(|scope| {
            scoping
                .scope_ancestors(scope)
                .any(|ancestor| ancestor == scoping.symbol_scope_id(symbol))
        });
        spelled && inside
    }
}

pub(super) fn settle_bound(
    program: &Program<'_>,
    scoping: &Scoping,
    bound: &[Option<ReferenceId>],
    code: &str,
) -> bool {
    if bound.is_empty() {
        return true;
    }
    if with_scopes(scoping) {
        return false;
    }
    let mut wanted = FxHashMap::default();
    for reference in bound {
        let Some(symbol) = reference.and_then(|id| scoping.get_reference(id).symbol_id()) else {
            return false;
        };
        wanted.insert(symbol, Definitions::default());
    }
    let mut targets = Targets {
        scoping,
        printed: Printed { text: Some(code) },
        wanted,
        evals: Vec::new(),
    };
    targets.visit_program(program);
    let written: Vec<SymbolId> = targets
        .wanted
        .keys()
        .copied()
        .filter(|symbol| {
            targets
                .evals
                .iter()
                .any(|eval| eval.may_write(scoping, *symbol))
        })
        .collect();
    for symbol in written {
        if let Some(found) = targets.wanted.get_mut(&symbol) {
            found.poisoned = true;
        }
    }
    let has_eval = !targets.evals.is_empty();
    targets.wanted.iter().all(|(symbol, found)| {
        if has_eval && found.skipped_free_flag {
            return false;
        }
        let writes = scoping
            .get_resolved_references(*symbol)
            .filter(|reference| reference.is_write())
            .count();
        !found.poisoned && found.values == 1 && found.guarded && writes == found.assigned
    })
}

impl Targets<'_, '_> {
    fn define(&mut self, symbol: Option<SymbolId>, value: &Expression<'_>, assigned: bool) {
        let printed = self.printed;
        let Some(found) = symbol.and_then(|symbol| self.wanted.get_mut(&symbol)) else {
            return;
        };
        found.values += 1;
        found.assigned += usize::from(assigned);
        let verdict = judge_handed_out(value, printed, Some(self.scoping));
        found.guarded = verdict.guarded;
        found.skipped_free_flag = verdict.skipped_free_flag;
    }
}

impl<'a> VisitJs<'a> for Targets<'_, '_> {
    fn visit_variable_declarator(&mut self, it: &VariableDeclarator<'a>) {
        let BindingPattern::BindingIdentifier(id) = &it.id else {
            walk_js::walk_variable_declarator(self, it);
            return;
        };
        if let Some(init) = &it.init {
            self.define(id.symbol_id.get(), init, false);
            self.visit_expression(init);
        }
    }

    fn visit_assignment_expression(&mut self, it: &AssignmentExpression<'a>) {
        if it.operator == AssignmentOperator::Assign {
            if let AssignmentTarget::AssignmentTargetIdentifier(id) = &it.left {
                let symbol = id
                    .reference_id
                    .get()
                    .and_then(|reference| self.scoping.get_reference(reference).symbol_id());
                self.define(symbol, &it.right, true);
            }
        }
        walk_js::walk_assignment_expression(self, it);
    }

    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        if let Some(eval) = eval_text(it, self.scoping) {
            self.evals.push(eval);
        }
        walk_js::walk_call_expression(self, it);
    }

    fn visit_binding_identifier(&mut self, it: &BindingIdentifier<'a>) {
        if let Some(found) = it
            .symbol_id
            .get()
            .and_then(|symbol| self.wanted.get_mut(&symbol))
        {
            found.poisoned = true;
        }
    }
}
