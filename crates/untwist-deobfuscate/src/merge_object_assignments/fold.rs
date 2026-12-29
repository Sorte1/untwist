use oxc_allocator::{Box as ABox, Vec as AVec};
use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_span::{GetSpan, Span, SPAN};
use oxc_syntax::symbol::{SymbolFlags, SymbolId};
use rustc_hash::FxHashSet;
use std::borrow::Cow;
use untwist_core::ast_util::global::{global_is_written, is_global_reference};
use untwist_core::ast_util::js_text::js_text;
use untwist_core::ast_util::prop::prop_name;
use untwist_core::ast_util::respan::{fresh_spans, synthetic_spans_exhausted};
use untwist_core::pass::Cx;
use untwist_core::semantic::{is_constant_binding, write_reference_count};

use super::inert::{Inert, Settled};
use super::local::{function_local_site, Captured, Local, Site};
use crate::bindings::{reference_symbol, resolved_symbol};
use crate::control_flow_object::{single_declarator, OBJECT_PROTOTYPE_KEYS};
use crate::notes;
use crate::probe::expression_contains;

pub(super) const PROTO_KEY: &str = "__proto__";

pub(super) fn empty_object_binding(
    stmt: &Statement<'_>,
    scoping: &Scoping,
) -> Option<(SymbolId, bool)> {
    let (id, init) = single_declarator(stmt)?;
    let Expression::ObjectExpression(object) = init? else {
        return None;
    };
    if !object.properties.is_empty() {
        return None;
    }
    let symbol = id.symbol_id.get()?;
    Some((symbol, is_constant_binding(scoping, symbol)))
}

fn is_plain_head(object: &ObjectExpression<'_>) -> bool {
    object.properties.iter().all(|property| {
        let ObjectPropertyKind::ObjectProperty(property) = property else {
            return false;
        };
        property.kind == PropertyKind::Init
            && !property.computed
            && prop_name(&property.key).is_some_and(|name| name != PROTO_KEY)
    })
}

fn headed_object_binding(
    stmt: &Statement<'_>,
    scoping: &Scoping,
    literal_heads: bool,
) -> Option<(SymbolId, bool)> {
    if !literal_heads {
        return empty_object_binding(stmt, scoping);
    }
    let (id, init) = single_declarator(stmt)?;
    let Expression::ObjectExpression(object) = init? else {
        return None;
    };
    if !is_plain_head(object) {
        return None;
    }
    let symbol = id.symbol_id.get()?;
    Some((symbol, is_constant_binding(scoping, symbol)))
}

pub(super) fn plain_assignment<'k, 'a>(
    stmt: &'k Statement<'a>,
) -> Option<&'k AssignmentExpression<'a>> {
    let Statement::ExpressionStatement(statement) = stmt else {
        return None;
    };
    let Expression::AssignmentExpression(assignment) = &statement.expression else {
        return None;
    };
    (assignment.operator == AssignmentOperator::Assign).then_some(&**assignment)
}

pub(crate) enum MergedKey<'k, 'a> {
    Named(Cow<'k, str>),
    Numeric,
    Dynamic(&'k Expression<'a>),
}

pub(super) fn property_target<'k, 'a>(
    target: &'k AssignmentTarget<'a>,
) -> Option<(&'k Expression<'a>, MergedKey<'k, 'a>)> {
    match target {
        AssignmentTarget::StaticMemberExpression(member) if !member.optional => Some((
            &member.object,
            MergedKey::Named(Cow::Borrowed(member.property.name.as_str())),
        )),
        AssignmentTarget::ComputedMemberExpression(member) if !member.optional => {
            let key = match &member.expression {
                Expression::StringLiteral(literal) => MergedKey::Named(js_text(literal.value)),
                Expression::NumericLiteral(_) => MergedKey::Numeric,
                other => MergedKey::Dynamic(other),
            };
            Some((&member.object, key))
        }
        _ => None,
    }
}

fn is_inert_operand(expr: &Expression<'_>) -> bool {
    match expr {
        Expression::Identifier(_)
        | Expression::StringLiteral(_)
        | Expression::NumericLiteral(_)
        | Expression::BooleanLiteral(_)
        | Expression::NullLiteral(_)
        | Expression::BigIntLiteral(_)
        | Expression::RegExpLiteral(_) => true,
        Expression::TemplateLiteral(template) => template.expressions.is_empty(),
        _ => false,
    }
}

pub(super) fn dynamic_key_symbol(key: &Expression<'_>, scoping: &Scoping) -> Option<SymbolId> {
    let Expression::Identifier(reference) = key else {
        return None;
    };
    resolved_symbol(reference, scoping)
}

const WELL_KNOWN_SYMBOLS: [&str; 13] = [
    "asyncIterator",
    "hasInstance",
    "isConcatSpreadable",
    "iterator",
    "match",
    "matchAll",
    "replace",
    "search",
    "species",
    "split",
    "toPrimitive",
    "toStringTag",
    "unscopables",
];

fn is_well_known_symbol(key: &Expression<'_>, scoping: &Scoping) -> bool {
    let Expression::StaticMemberExpression(member) = key else {
        return false;
    };
    let Expression::Identifier(root) = &member.object else {
        return false;
    };
    !member.optional
        && WELL_KNOWN_SYMBOLS.contains(&member.property.name.as_str())
        && root.name == "Symbol"
        && is_global_reference(scoping, root)
        && !global_is_written(scoping, "Symbol")
}

fn runs_code(expr: &Expression<'_>) -> bool {
    matches!(
        expr,
        Expression::CallExpression(_)
            | Expression::NewExpression(_)
            | Expression::TaggedTemplateExpression(_)
            | Expression::ImportExpression(_)
            | Expression::AwaitExpression(_)
            | Expression::YieldExpression(_)
    )
}

fn is_unsafe_value(expr: &Expression<'_>, symbol: SymbolId, scoping: &Scoping) -> bool {
    expression_contains(expr, |inner| {
        runs_code(inner) || reference_symbol(inner, scoping) == Some(symbol)
    })
}

fn is_symbol_method(key: &MergedKey<'_, '_>, value: &Expression<'_>, scoping: &Scoping) -> bool {
    let function = matches!(
        value.without_parentheses(),
        Expression::FunctionExpression(_) | Expression::ArrowFunctionExpression(_)
    );
    function && matches!(key, MergedKey::Dynamic(expr) if is_well_known_symbol(expr, scoping))
}

fn unsafe_operand(
    (key, value): (&MergedKey<'_, '_>, &Expression<'_>),
    symbol: SymbolId,
    rule: &KeyRule<'_>,
    scoping: &Scoping,
) -> bool {
    if rule.pristine && is_symbol_method(key, value, scoping) {
        return expression_contains(value, |inner| {
            reference_symbol(inner, scoping) == Some(symbol)
        });
    }
    is_unsafe_value(value, symbol, scoping)
}

pub(crate) struct KeyRule<'k> {
    pub(crate) conservative: bool,
    pub(crate) pristine: bool,
    pub(crate) literal_heads: bool,
    pub(crate) keeps_rebound: bool,
    pub(crate) resolved: &'k FxHashSet<SymbolId>,
}

impl KeyRule<'_> {
    fn accepts(&self, key: &MergedKey<'_, '_>, scoping: &Scoping) -> Option<bool> {
        match key {
            MergedKey::Named(name) => (*name != PROTO_KEY).then_some(false),
            MergedKey::Numeric => Some(false),
            MergedKey::Dynamic(_) if self.conservative => Some(true),
            MergedKey::Dynamic(expr) if self.pristine && is_well_known_symbol(expr, scoping) => {
                Some(false)
            }
            MergedKey::Dynamic(expr) => dynamic_key_symbol(expr, scoping)
                .filter(|symbol| self.resolved.contains(symbol))
                .map(|_| false),
        }
    }
}

fn folds_into_object(
    stmt: &Statement<'_>,
    symbol: SymbolId,
    rule: &KeyRule<'_>,
    inert: &mut Inert<'_, '_>,
    local: &mut Local<'_, '_>,
) -> Option<bool> {
    let scoping = inert.scoping;
    let assignment = plain_assignment(stmt)?;
    let (object, key) = property_target(&assignment.left)?;
    let adopted = rule.accepts(&key, scoping)?;
    if reference_symbol(object, scoping) != Some(symbol) {
        return None;
    }
    if reorders_key_conversion(&key, &assignment.right) {
        return None;
    }
    if unsafe_operand((&key, &assignment.right), symbol, rule, scoping) {
        return None;
    }
    if !inert.accepts(&assignment.right) && !local.admits(symbol, &key, &assignment.right) {
        return None;
    }
    Some(adopted)
}

fn is_object_expression(expr: &Expression<'_>) -> bool {
    match expr {
        Expression::ParenthesizedExpression(inner) => is_object_expression(&inner.expression),
        Expression::ObjectExpression(_)
        | Expression::ArrayExpression(_)
        | Expression::FunctionExpression(_)
        | Expression::ArrowFunctionExpression(_)
        | Expression::ClassExpression(_)
        | Expression::NewExpression(_)
        | Expression::RegExpLiteral(_) => true,
        _ => false,
    }
}

fn reorders_key_conversion(key: &MergedKey<'_, '_>, value: &Expression<'_>) -> bool {
    match key {
        MergedKey::Dynamic(expr) => is_object_expression(expr) && !is_inert_operand(value),
        _ => false,
    }
}

fn merged_operands_are_inert(stmt: &Statement<'_>) -> bool {
    let Some(assignment) = plain_assignment(stmt) else {
        return false;
    };
    let Some((_, key)) = property_target(&assignment.left) else {
        return false;
    };
    let key_is_inert = match key {
        MergedKey::Dynamic(expr) => is_inert_operand(expr),
        _ => true,
    };
    key_is_inert && is_inert_operand(&assignment.right)
}

fn rebinds_the_object(stmt: &Statement<'_>, symbol: SymbolId, scoping: &Scoping) -> bool {
    let Some(assignment) = plain_assignment(stmt) else {
        return false;
    };
    let AssignmentTarget::AssignmentTargetIdentifier(target) = &assignment.left else {
        return false;
    };
    resolved_symbol(target, scoping) == Some(symbol)
}

fn every_write_follows_an_inert_run(
    stmts: &[Statement<'_>],
    fold: &Fold,
    scoping: &Scoping,
) -> bool {
    let run = fold.index + 1..fold.index + 1 + fold.count;
    if !stmts[run.clone()].iter().all(merged_operands_are_inert) {
        return false;
    }
    let after = stmts
        .iter()
        .skip(run.end)
        .filter(|stmt| rebinds_the_object(stmt, fold.symbol, scoping))
        .count();
    after == write_reference_count(scoping, fold.symbol)
}

fn is_a_script_variable(symbol: SymbolId, scoping: &Scoping) -> bool {
    scoping.symbol_scope_id(symbol) == scoping.root_scope_id()
        && scoping
            .symbol_flags(symbol)
            .contains(SymbolFlags::FunctionScopedVariable)
}

fn creates_its_own_property(stmt: &Statement<'_>) -> bool {
    let key = plain_assignment(stmt).and_then(|assignment| property_target(&assignment.left));
    match key {
        Some((_, MergedKey::Named(name))) => !OBJECT_PROTOTYPE_KEYS.contains(&name.as_ref()),
        Some((_, MergedKey::Numeric)) => true,
        _ => false,
    }
}

pub(super) fn starts_a_rebound_run(
    head: &Statement<'_>,
    next: &Statement<'_>,
    scoping: &Scoping,
) -> bool {
    let object = plain_assignment(next).and_then(|assignment| property_target(&assignment.left));
    let Some((object, _)) = object else {
        return false;
    };
    headed_object_binding(head, scoping, true).is_some_and(|(symbol, constant)| {
        !constant
            && reference_symbol(object, scoping) == Some(symbol)
            && !is_a_script_variable(symbol, scoping)
            && creates_its_own_property(next)
    })
}

fn nothing_runs_inside_the_run(stmts: &[Statement<'_>], fold: &Fold, scoping: &Scoping) -> bool {
    let run = fold.index + 1..fold.index + 1 + fold.count;
    !is_a_script_variable(fold.symbol, scoping) && stmts[run].iter().all(creates_its_own_property)
}

struct Fold {
    index: usize,
    count: usize,
    symbol: SymbolId,
    adopted: bool,
}

struct Memo {
    settled: Settled,
    site: Option<Site>,
    captured: Option<Captured>,
}

fn plan_at(
    stmts: &[Statement<'_>],
    index: usize,
    scoping: &Scoping,
    rule: &KeyRule<'_>,
    memo: &mut Memo,
) -> Option<Fold> {
    let (symbol, constant) = headed_object_binding(stmts.get(index)?, scoping, rule.literal_heads)?;
    let mut count = 0usize;
    let mut adopted = false;
    let mut inert = Inert {
        stmts,
        before: index,
        scoping,
        settled: &mut memo.settled,
    };
    let mut local = Local {
        stmts,
        index,
        scoping,
        site: memo.site,
        captured: &mut memo.captured,
    };
    while let Some(taken) = stmts
        .get(index + 1 + count)
        .and_then(|stmt| folds_into_object(stmt, symbol, rule, &mut inert, &mut local))
    {
        adopted |= taken;
        count += 1;
    }
    if count == 0 {
        return None;
    }
    let fold = Fold {
        index,
        count,
        symbol,
        adopted,
    };
    let merges = constant
        || every_write_follows_an_inert_run(stmts, &fold, scoping)
        || (!rule.keeps_rebound && nothing_runs_inside_the_run(stmts, &fold, scoping));
    merges.then_some(fold)
}

fn plan_fold(
    stmts: &[Statement<'_>],
    from: usize,
    scoping: &Scoping,
    rule: &KeyRule<'_>,
    memo: &mut Memo,
) -> Option<Fold> {
    (from..stmts.len()).find_map(|index| plan_at(stmts, index, scoping, rule, memo))
}

fn merged_key<'a>(
    target: AssignmentTarget<'a>,
    cx: &Cx<'a, '_>,
) -> Option<(PropertyKey<'a>, bool)> {
    match target {
        AssignmentTarget::StaticMemberExpression(member) => {
            let property = member.unbox().property;
            Some((
                PropertyKey::new_static_identifier(property.span, property.name, cx),
                false,
            ))
        }
        AssignmentTarget::ComputedMemberExpression(member) => {
            Some(match member.unbox().expression {
                Expression::StringLiteral(literal) => (PropertyKey::StringLiteral(literal), false),
                Expression::NumericLiteral(literal) => {
                    (PropertyKey::NumericLiteral(literal), false)
                }
                other => (PropertyKey::from(other), true),
            })
        }
        _ => None,
    }
}

fn merged_property<'a>(
    stmt: &mut Statement<'a>,
    span: Span,
    cx: &Cx<'a, '_>,
) -> Option<ObjectPropertyKind<'a>> {
    let Statement::ExpressionStatement(statement) = stmt else {
        return None;
    };
    let placeholder = Expression::new_null_literal(SPAN, cx);
    let assignment = match std::mem::replace(&mut statement.expression, placeholder) {
        Expression::AssignmentExpression(assignment) => assignment.unbox(),
        restored => {
            statement.expression = restored;
            return None;
        }
    };
    let (key, computed) = merged_key(assignment.left, cx)?;
    Some(ObjectPropertyKind::new_object_property(
        span,
        PropertyKind::Init,
        key,
        cx.unnamed_value(assignment.right),
        false,
        false,
        computed,
        cx,
    ))
}

fn take_object_literal<'a>(stmt: &mut Statement<'a>) -> Option<ABox<'a, ObjectExpression<'a>>> {
    let Statement::VariableDeclaration(declaration) = stmt else {
        return None;
    };
    let declarator = declaration.declarations.first_mut()?;
    match declarator.init.take()? {
        Expression::ObjectExpression(object) => Some(object),
        restored => {
            declarator.init = Some(restored);
            None
        }
    }
}

fn restore_object_literal<'a>(
    stmt: &mut Statement<'a>,
    object: ABox<'a, ObjectExpression<'a>>,
) -> bool {
    let Statement::VariableDeclaration(declaration) = stmt else {
        return false;
    };
    let Some(declarator) = declaration.declarations.first_mut() else {
        return false;
    };
    declarator.init = Some(Expression::ObjectExpression(object));
    true
}

fn take_object_literal_with_spans<'a>(
    declaration: &mut Statement<'a>,
    count: usize,
    reserve: impl FnOnce(usize) -> Option<Vec<Span>>,
) -> Option<(ABox<'a, ObjectExpression<'a>>, Vec<Span>)> {
    let object = take_object_literal(declaration)?;
    match reserve(count) {
        Some(spans) => Some((object, spans)),
        None => {
            restore_object_literal(declaration, object);
            None
        }
    }
}

fn merge_run_into_declaration<'a>(run: &mut [Statement<'a>], cx: &Cx<'a, '_>) -> bool {
    let Some((declaration, assignments)) = run.split_first_mut() else {
        return false;
    };
    let Some((mut object, spans)) =
        take_object_literal_with_spans(declaration, assignments.len(), fresh_spans)
    else {
        return false;
    };
    for (statement, span) in assignments.iter_mut().zip(spans) {
        let Some(property) = merged_property(statement, span, cx) else {
            return false;
        };
        object.properties.push(property);
    }
    restore_object_literal(declaration, object)
}

fn commit_fold<'a>(stmts: &mut AVec<'a, Statement<'a>>, plan: &Fold, cx: &Cx<'a, '_>) -> bool {
    let end = plan.index + plan.count + 1;
    if stmts.len() < end || !merge_run_into_declaration(&mut stmts[plan.index..end], cx) {
        return false;
    }
    let run: Vec<Statement<'a>> = stmts.drain(plan.index..end).collect();
    let Some(declaration) = run.into_iter().next() else {
        return false;
    };
    stmts.insert(plan.index, declaration);
    true
}

pub(super) fn fold_assignments<'a>(
    stmts: &mut AVec<'a, Statement<'a>>,
    folded: &mut FxHashSet<Span>,
    rule: &KeyRule<'_>,
    cx: &mut Cx<'a, '_>,
) -> usize {
    let mut from = 0usize;
    let mut total = 0usize;
    let mut memo = Memo {
        settled: Settled::default(),
        site: function_local_site(cx),
        captured: None,
    };
    while let Some(plan) = plan_fold(stmts, from, cx.scoping(), rule, &mut memo) {
        let Some(count) = fold_one(stmts, &plan, folded, cx) else {
            break;
        };
        total += count;
        from = plan.index + 1;
    }
    total
}

fn fold_one<'a>(
    stmts: &mut AVec<'a, Statement<'a>>,
    plan: &Fold,
    folded: &mut FxHashSet<Span>,
    cx: &mut Cx<'a, '_>,
) -> Option<usize> {
    let statement = stmts.get(plan.index).map(GetSpan::span);
    if synthetic_spans_exhausted() {
        cx.note(notes::MERGE_SPANS_EXHAUSTED, statement);
        return None;
    }
    if !commit_fold(stmts, plan, &*cx) {
        cx.note(
            notes::planned_and_applied_edits(super::PASS, plan.count, 0),
            None,
        );
        return None;
    }
    if plan.adopted {
        cx.progress(notes::MERGE_ADOPTED_DYNAMIC_KEY, statement);
    }
    if let Some(statement) = statement {
        folded.insert(statement);
    }
    Some(plan.count)
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use oxc_allocator::Allocator;
    use oxc_span::Span;
    use untwist_core::ast_util::respan::{fresh_span_with, SpanCounter};
    use untwist_core::parse::parse_program;
    use untwist_core::print::{print, PrintStyle};

    use super::take_object_literal_with_spans;

    const DECLARATION: &str = "var o = { a: 1, b: [2, 3] };";

    fn reserve_from(counter: &SpanCounter, count: usize) -> Option<Vec<Span>> {
        (0..count).map(|_| fresh_span_with(counter)).collect()
    }

    #[test]
    fn a_failed_reservation_puts_the_literal_back_unchanged() {
        let alloc = Allocator::default();
        let mut parsed = parse_program(&alloc, DECLARATION);
        let before = print(&parsed.program, PrintStyle::Compact);
        let counter = SpanCounter::starting_at(u64::from(u32::MAX));
        assert!(counter.is_exhausted());
        let taken = take_object_literal_with_spans(&mut parsed.program.body[0], 2, |count| {
            reserve_from(&counter, count)
        });
        assert!(taken.is_none());
        assert_eq!(print(&parsed.program, PrintStyle::Compact), before);
    }

    #[test]
    fn no_span_is_reserved_when_there_is_no_literal_to_take() {
        let alloc = Allocator::default();
        let mut parsed = parse_program(&alloc, "var o = f();");
        let before = print(&parsed.program, PrintStyle::Compact);
        let reserved = Cell::new(false);
        let taken = take_object_literal_with_spans(&mut parsed.program.body[0], 2, |_| {
            reserved.set(true);
            None
        });
        assert!(taken.is_none());
        assert!(!reserved.get());
        assert_eq!(print(&parsed.program, PrintStyle::Compact), before);
    }

    #[test]
    fn a_granted_reservation_hands_over_the_literal_and_every_span() {
        let alloc = Allocator::default();
        let mut parsed = parse_program(&alloc, DECLARATION);
        let counter = SpanCounter::new();
        let taken = take_object_literal_with_spans(&mut parsed.program.body[0], 2, |count| {
            reserve_from(&counter, count)
        });
        assert_eq!(
            taken.map(|(object, spans)| (object.properties.len(), spans.len())),
            Some((2, 2))
        );
    }
}
