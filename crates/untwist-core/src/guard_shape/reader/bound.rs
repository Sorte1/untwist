use std::cell::OnceCell;

use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_span::Span;
use oxc_syntax::operator::AssignmentOperator;
use oxc_syntax::reference::ReferenceId;
use oxc_syntax::scope::{ScopeFlags, ScopeId};
use oxc_syntax::symbol::SymbolId;
use rustc_hash::FxHashMap;

use super::super::controller::{
    chosen_function, handed_out_params, handed_out_target, is_a_target_of, Forwarded,
};
use super::returned::is_returned_by;
use super::unseen::{is_plain_data, Unseen};
use super::{names, Printed};
use crate::host_globals::{is_host_global, is_host_global_property};
use crate::semantic::{is_foreign_global, keyed_by_another_input};
use crate::visit_js::{walk_js, VisitJs};

const MORE_HOST_NAMES: [&str; 4] = ["CloseEvent", "EventSource", "Storage", "URLPattern"];

const READER_PARAMS: std::ops::RangeInclusive<usize> = 2..=3;

pub(super) struct Verdict {
    pub(super) guarded: bool,
    pub(super) resets_to_undefined: bool,
    pub(super) skipped_free_flag: bool,
}

pub(super) fn judge_handed_out<'a>(
    value: &Expression<'a>,
    printed: Printed<'_>,
    flags: Option<Flags<'_>>,
) -> Verdict {
    let mut handed = HandedOut {
        value,
        printed,
        flags,
        skipped_free_flag: false,
        resets_to_undefined: false,
        open: Vec::new(),
        confined_flag: None,
        seen: false,
        broken: false,
    };
    VisitJs::visit_expression(&mut handed, value);
    Verdict {
        guarded: handed.seen && !handed.broken,
        resets_to_undefined: handed.resets_to_undefined,
        skipped_free_flag: handed.skipped_free_flag,
    }
}

#[derive(Clone, Copy)]
pub(super) struct Flags<'t> {
    program: &'t Program<'t>,
    scoping: &'t Scoping,
    unseen: &'t OnceCell<Unseen>,
}

impl<'t> Flags<'t> {
    pub(super) fn new(
        program: &'t Program<'t>,
        scoping: &'t Scoping,
        unseen: &'t OnceCell<Unseen>,
    ) -> Self {
        Flags {
            program,
            scoping,
            unseen,
        }
    }
}

impl Flags<'_> {
    pub(super) fn undefined_is_the_global_one(&self) -> bool {
        let written = self
            .scoping
            .root_unresolved_references()
            .get(UNDEFINED)
            .is_some_and(|references| {
                references
                    .iter()
                    .any(|id| self.scoping.get_reference(*id).is_write())
            });
        !written && !self.scoping.symbol_names().any(|name| name == UNDEFINED)
    }

    fn is_never_on(&self, flag: &Expression<'_>, may_be_switched_off: bool) -> bool {
        let Expression::Identifier(flag) = flag.without_parentheses() else {
            return false;
        };
        let unresolved = flag
            .reference_id
            .get()
            .is_some_and(|id| self.scoping.get_reference(id).symbol_id().is_none());
        unresolved
            && !is_known_or_foreign(flag.name.as_str())
            && self
                .scoping
                .root_unresolved_references()
                .get(flag.name.as_str())
                .is_some_and(|references| {
                    references.iter().all(|id| {
                        self.is_read(*id) || may_be_switched_off && self.unseen().switches_off(*id)
                    })
                })
            && !self.unseen().may_write(flag.name.as_str())
    }

    pub(super) fn is_written_once(&self, variable: Option<SymbolId>) -> bool {
        variable.is_some_and(|symbol| {
            let assigned = self
                .scoping
                .get_resolved_references(symbol)
                .filter(|reference| reference.is_write())
                .count();
            assigned + self.unseen().declared_values(symbol) == 1
        })
    }

    pub(super) fn symbol_of(&self, reference: Option<ReferenceId>) -> Option<SymbolId> {
        reference.and_then(|id| self.scoping.get_reference(id).symbol_id())
    }

    fn is_read(&self, reference: ReferenceId) -> bool {
        !self.scoping.get_reference(reference).is_write()
    }

    fn unseen(&self) -> &Unseen {
        self.unseen
            .get_or_init(|| Unseen::of(self.program, self.scoping))
    }

    fn hides_arguments(&self) -> bool {
        [ARGUMENTS, CALLER]
            .iter()
            .all(|name| !self.unseen().spells(name) && !keyed_by_another_input(name))
    }
}

fn is_known_or_foreign(name: &str) -> bool {
    is_foreign_global(name)
        || is_host_global(name)
        || is_host_global_property(name)
        || MORE_HOST_NAMES.contains(&name)
}

struct HandedOut<'a, 'v, 't> {
    value: &'v Expression<'a>,
    printed: Printed<'t>,
    flags: Option<Flags<'t>>,
    skipped_free_flag: bool,
    resets_to_undefined: bool,
    open: Vec<Forwarded<'a>>,
    confined_flag: Option<Ident<'a>>,
    seen: bool,
    broken: bool,
}

impl<'a> VisitJs<'a> for HandedOut<'a, '_, '_> {
    crate::hooks!(
        visit_function,
        visit_conditional_expression,
        visit_assignment_expression
    );

    fn visit_assignment_expression(&mut self, it: &AssignmentExpression<'a>) {
        self.resets_to_undefined |=
            it.operator == AssignmentOperator::Assign && names(&it.right, UNDEFINED);
        walk_js::walk_assignment_expression(self, it);
    }

    fn visit_function(&mut self, it: &Function<'a>, flags: ScopeFlags) {
        self.broken |= !self.printed.on_one_line(it.span)
            && self.open.iter().any(|params| is_a_target_of(it, params));
        let params = READER_PARAMS
            .contains(&it.params.items.len())
            .then(|| handed_out_params(it))
            .flatten();
        let outer = self.open.len();
        let confined = params
            .as_ref()
            .filter(|_| self.flags.is_some())
            .and_then(|[_, callee]| self.confining_flag(it, callee.as_str()));
        let around = std::mem::replace(&mut self.confined_flag, confined);
        self.seen |= params.is_some();
        self.open.extend(params);
        walk_js::walk_function(self, it, flags);
        self.open.truncate(outer);
        self.confined_flag = around;
    }

    fn visit_conditional_expression(&mut self, it: &ConditionalExpression<'a>) {
        let across =
            chosen_function(it).is_some_and(|target| !self.printed.on_one_line(target.span));
        let free = across && self.flags.is_some_and(|flags| self.is_off(flags, &it.test));
        self.skipped_free_flag |= free;
        self.broken |= across && !free;
        walk_js::walk_conditional_expression(self, it);
    }
}

impl<'a> HandedOut<'a, '_, '_> {
    fn is_off(&self, flags: Flags<'_>, test: &Expression<'_>) -> bool {
        let confined = self.confined_flag.is_some() && flags.hides_arguments();
        confined && self.shares_the_confined_flag(test)
            || flags.is_never_on(test, self.open.is_empty() || confined)
    }

    fn shares_the_confined_flag(&self, test: &Expression<'_>) -> bool {
        self.confined_flag
            .as_ref()
            .is_some_and(|flag| names(test, flag.as_str()))
    }

    fn confining_flag(&self, handed_out: &Function<'a>, callee: &str) -> Option<Ident<'a>> {
        let target = handed_out_target(handed_out)?;
        let mut mentions = Mentions {
            callee,
            target: target.span,
            nested: 0,
            flag: None,
            found: false,
        };
        mentions.visit_formal_parameters(&handed_out.params);
        mentions.visit_function_body(handed_out.body.as_ref()?);
        (self.printed.on_one_line(target.span)
            && !mentions.found
            && is_returned_by(self.value, handed_out.span))
        .then_some(mentions.flag)
        .flatten()
    }
}

struct Mentions<'a, 'n> {
    callee: &'n str,
    target: Span,
    nested: u32,
    flag: Option<Ident<'a>>,
    found: bool,
}

impl<'a> VisitJs<'a> for Mentions<'a, '_> {
    crate::hooks!(
        visit_function,
        visit_conditional_expression,
        visit_identifier_reference
    );

    fn visit_function(&mut self, it: &Function<'a>, flags: ScopeFlags) {
        if it.span == self.target {
            return;
        }
        self.nested += 1;
        walk_js::walk_function(self, it, flags);
        self.nested -= 1;
    }

    fn visit_conditional_expression(&mut self, it: &ConditionalExpression<'a>) {
        if let (Expression::Identifier(flag), Some(target)) = (&it.test, chosen_function(it)) {
            if target.span == self.target {
                self.flag = Some(flag.name);
            }
        }
        walk_js::walk_conditional_expression(self, it);
    }

    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        self.found |= it.name == self.callee || it.name == ARGUMENTS && self.nested == 0;
    }
}

#[derive(Default)]
struct Definitions {
    readers: Vec<Option<SymbolId>>,
    values: u32,
    assigned: usize,
    guarded: u32,
    plain: u32,
    skipped_free_flag: bool,
    resets_to_undefined: bool,
    poisoned: bool,
}

struct Targets<'s, 't> {
    flags: Flags<'s>,
    printed: Printed<'t>,
    wanted: FxHashMap<SymbolId, Definitions>,
    evals: Vec<DirectEval>,
}

const ARGUMENTS: &str = "arguments";
const CALLER: &str = "caller";
pub(super) const EVAL: &str = "eval";
const UNDEFINED: &str = "undefined";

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

pub(super) fn may_be_declared_at_run_time(program: &Program<'_>, scoping: &Scoping) -> bool {
    let mut found = EvalCalls { any: false };
    found.visit_program(program);
    found.any || with_scopes(scoping)
}

struct EvalCalls {
    any: bool,
}

impl<'a> VisitJs<'a> for EvalCalls {
    crate::hooks!(visit_call_expression);

    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        self.any |= names(&it.callee, EVAL);
        walk_js::walk_call_expression(self, it);
    }
}

pub(super) struct BoundReader {
    pub(super) controller: Option<ReferenceId>,
    pub(super) variable: Option<SymbolId>,
}

pub(super) fn settle_bound(
    program: &Program<'_>,
    flags: Flags<'_>,
    bound: &[BoundReader],
    code: &str,
) -> bool {
    let scoping = flags.scoping;
    if bound.is_empty() {
        return true;
    }
    if with_scopes(scoping) {
        return false;
    }
    let mut wanted: FxHashMap<SymbolId, Definitions> = FxHashMap::default();
    for reader in bound {
        let Some(symbol) = flags.symbol_of(reader.controller) else {
            return false;
        };
        wanted
            .entry(symbol)
            .or_default()
            .readers
            .push(reader.variable);
    }
    let mut targets = Targets {
        flags,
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
        if has_eval && (found.skipped_free_flag || found.resets_to_undefined)
            || found.resets_to_undefined && !flags.undefined_is_the_global_one()
            || found.skipped_free_flag
                && !found
                    .readers
                    .iter()
                    .all(|variable| flags.is_written_once(*variable))
        {
            return false;
        }
        let writes = scoping
            .get_resolved_references(*symbol)
            .filter(|reference| reference.is_write())
            .count();
        !found.poisoned
            && found.guarded > 0
            && found.values == found.guarded + found.plain
            && writes == found.assigned
    })
}

impl Targets<'_, '_> {
    fn define(&mut self, symbol: Option<SymbolId>, value: &Expression<'_>, assigned: bool) {
        let printed = self.printed;
        let flags = self.flags;
        let Some(found) = symbol.and_then(|symbol| self.wanted.get_mut(&symbol)) else {
            return;
        };
        found.values += 1;
        found.assigned += usize::from(assigned);
        let verdict = judge_handed_out(value, printed, Some(flags));
        found.guarded += u32::from(verdict.guarded);
        found.plain += u32::from(is_plain_data(value));
        found.skipped_free_flag |= verdict.skipped_free_flag;
        found.resets_to_undefined |= verdict.resets_to_undefined;
    }
}

impl<'a> VisitJs<'a> for Targets<'_, '_> {
    crate::hooks!(
        visit_variable_declarator,
        visit_assignment_expression,
        visit_call_expression,
        visit_binding_identifier
    );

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
                    .and_then(|reference| self.flags.scoping.get_reference(reference).symbol_id());
                self.define(symbol, &it.right, true);
            }
        }
        walk_js::walk_assignment_expression(self, it);
    }

    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        if let Some(eval) = eval_text(it, self.flags.scoping) {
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
