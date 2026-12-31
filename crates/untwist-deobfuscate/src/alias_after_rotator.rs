use oxc_ast::ast::{Program, Statement};
use oxc_semantic::Scoping;
use oxc_span::{GetSpan, Span};
use rustc_hash::FxHashSet;
use untwist_core::ast_util::matcher::statement_iife;
use untwist_core::pass::Cx;
use untwist_core::semantic::{other_inputs_given, top_level_is_local};

use crate::bridge::rotators_touching_only_their_unit;
use crate::init_order::InitOrder;
use crate::proof::LiteralBindings;
use crate::stamp::is_unedited;
use crate::wrappers::AliasSite;

fn statements_before<'s, 'a>(
    program: &'s Program<'a>,
    statement: Span,
) -> Option<&'s [Statement<'a>]> {
    let index = program
        .body
        .iter()
        .position(|other| other.span() == statement)?;
    program.body.get(..index)
}

fn could_be_rotators(
    before: &[Statement<'_>],
    literals: &LiteralBindings,
    scoping: &Scoping,
) -> bool {
    before.iter().all(|statement| {
        statement_iife(statement).is_some() || literals.inert_statement(scoping, statement)
    })
}

pub(crate) fn aliases_after_rotators(
    program: &Program<'_>,
    cx: &Cx<'_, '_>,
    refused: &[&AliasSite],
    order: &InitOrder,
) -> FxHashSet<Span> {
    let shares_a_global = other_inputs_given() && !top_level_is_local(program);
    if refused.is_empty() || shares_a_global || cx.opts.nested_root {
        return FxHashSet::default();
    }
    let scoping = cx.scoping();
    let literals = LiteralBindings::new(program, scoping);
    let candidates: Vec<(Span, &[Statement<'_>])> = refused
        .iter()
        .filter_map(|site| {
            let slot = order.declaration_slot(site.statement)?;
            let before = statements_before(program, site.statement)?;
            (order.is_read_only_past(slot, site.symbol)
                && could_be_rotators(before, &literals, scoping))
            .then_some((site.statement, before))
        })
        .collect();
    if candidates.is_empty() {
        return FxHashSet::default();
    }
    let rotators = rotators_touching_only_their_unit(program, scoping, is_unedited(cx));
    candidates
        .into_iter()
        .filter(|(_, before)| {
            before.iter().all(|statement| {
                rotators.contains(&statement.span()) || literals.inert_statement(scoping, statement)
            })
        })
        .map(|(statement, _)| statement)
        .collect()
}
