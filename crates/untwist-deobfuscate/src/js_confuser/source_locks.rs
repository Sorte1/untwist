use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_span::Span;
use oxc_syntax::operator::BinaryOperator;
use oxc_syntax::symbol::SymbolId;
use untwist_core::visit_js::VisitJs;

use super::source_facts::Facts;
use super::source_flow::{a_hash_reaches_a_text, Flow};

pub(super) const CODE_UNIT_READS: [&str; 2] = ["charCodeAt", "codePointAt"];
pub(super) const MAX_ROUNDS: usize = 16;

pub(super) struct SourceLock {
    pub(super) test: Span,
    pub(super) checked: Span,
    pub(super) reader: Option<Span>,
}

pub(super) struct StoredHash {
    pub(super) test: Span,
    pub(super) checked: Span,
}

#[derive(Default)]
pub(super) struct SourceLocks {
    pub(super) traced: Vec<SourceLock>,
    pub(super) stored: Vec<StoredHash>,
    pub(super) may_hide_a_read: bool,
}

pub(super) fn symbol_of(expr: &Expression<'_>, scoping: &Scoping) -> Option<SymbolId> {
    super::ast::Ctx { scoping }.symbol(expr)
}

fn argument(call: &[Argument<'_>], scoping: &Scoping) -> Option<SymbolId> {
    symbol_of(call.first()?.as_expression()?, scoping)
}

pub(super) fn named_member<'k, 'a>(
    expr: &'k Expression<'a>,
) -> Option<(&'k Expression<'a>, &'a str)> {
    match expr.without_parentheses() {
        Expression::StaticMemberExpression(m) if !m.optional => {
            Some((&m.object, m.property.name.as_str()))
        }
        Expression::ComputedMemberExpression(m) if !m.optional => {
            Some((&m.object, text_key(&m.expression)?))
        }
        _ => None,
    }
}

pub(super) fn text_key<'a>(expr: &Expression<'a>) -> Option<&'a str> {
    match expr.without_parentheses() {
        Expression::StringLiteral(literal) => literal.value.as_str(),
        _ => None,
    }
}

pub(super) fn is_member_named(expr: &Expression<'_>, names: &[&str]) -> bool {
    named_member(expr).is_some_and(|(_, key)| names.contains(&key))
}

fn is_free(expr: &Expression<'_>, name: &str, scoping: &Scoping) -> bool {
    matches!(expr.without_parentheses(), Expression::Identifier(id) if id.name == name)
        && symbol_of(expr, scoping).is_none()
}

fn is_text(expr: &Expression<'_>) -> bool {
    matches!(
        expr.without_parentheses(),
        Expression::StringLiteral(_) | Expression::TemplateLiteral(_)
    )
}

pub(super) fn text_read_by_call(call: &CallExpression<'_>, scoping: &Scoping) -> Option<SymbolId> {
    if is_free(&call.callee, "String", scoping) {
        return argument(&call.arguments, scoping);
    }
    match named_member(&call.callee)? {
        (object, "toString") if call.arguments.is_empty() => symbol_of(object, scoping),
        (object, "call" | "apply")
            if is_member_named(object, &["toString"]) || is_free(object, "toString", scoping) =>
        {
            argument(&call.arguments, scoping)
        }
        _ => None,
    }
}

pub(super) fn text_read_by_hidden_key(
    call: &CallExpression<'_>,
    scoping: &Scoping,
) -> Option<SymbolId> {
    let Expression::ComputedMemberExpression(member) = call.callee.without_parentheses() else {
        return None;
    };
    let is_hidden = !matches!(
        member.expression.without_parentheses(),
        Expression::StringLiteral(_) | Expression::NumericLiteral(_)
    );
    (is_hidden && call.arguments.is_empty())
        .then(|| symbol_of(&member.object, scoping))
        .flatten()
}

pub(super) fn text_read_by_new(call: &NewExpression<'_>, scoping: &Scoping) -> Option<SymbolId> {
    is_free(&call.callee, "String", scoping)
        .then(|| argument(&call.arguments, scoping))
        .flatten()
}

pub(super) fn text_read_by_sum(sum: &BinaryExpression<'_>, scoping: &Scoping) -> Option<SymbolId> {
    if sum.operator != BinaryOperator::Addition {
        return None;
    }
    match (is_text(&sum.left), is_text(&sum.right)) {
        (true, _) => symbol_of(&sum.right, scoping),
        (_, true) => symbol_of(&sum.left, scoping),
        _ => None,
    }
}

pub(super) fn texts_read_by_template<'t>(
    template: &'t TemplateLiteral<'_>,
    scoping: &'t Scoping,
) -> impl Iterator<Item = SymbolId> + 't {
    template
        .expressions
        .iter()
        .filter_map(|part| symbol_of(part, scoping))
}

pub(super) fn texts_read(expr: &Expression<'_>, scoping: &Scoping, found: impl FnMut(SymbolId)) {
    let read = match expr {
        Expression::CallExpression(call) => text_read_by_call(call, scoping),
        Expression::NewExpression(call) => text_read_by_new(call, scoping),
        Expression::BinaryExpression(sum) => text_read_by_sum(sum, scoping),
        Expression::TemplateLiteral(template) => {
            return texts_read_by_template(template, scoping).for_each(found);
        }
        _ => None,
    };
    read.into_iter().for_each(found);
}

fn mentions_hashing(source: &str) -> bool {
    CODE_UNIT_READS
        .iter()
        .any(|name| untwist_core::text::contains(source, name))
}

pub(super) fn source_locks(program: &Program<'_>, scoping: &Scoping) -> SourceLocks {
    if !mentions_hashing(program.source_text) {
        return SourceLocks::default();
    }
    let Some(mut facts) = Facts::of(program, scoping) else {
        return SourceLocks::default();
    };
    SourceLocks {
        stored: facts.stored_hashes(program.source_text),
        may_hide_a_read: facts.may_hide_a_read(),
        traced: facts
            .with_hash_calls()
            .map(|facts| traced_locks(program, &facts))
            .unwrap_or_default(),
    }
}

#[inline(never)]
fn traced_locks(program: &Program<'_>, facts: &Facts<'_, '_>) -> Vec<SourceLock> {
    if facts.hash_calls.is_empty() && !a_hash_reaches_a_text(program, facts) {
        return Vec::new();
    }
    let mut flow = Flow::new(facts);
    flow.visit_program(program);
    let mut locks: Vec<SourceLock> = flow
        .tests()
        .iter()
        .flat_map(|(test, origin)| {
            facts.bound[&origin.target].iter().map(|index| SourceLock {
                test: *test,
                checked: facts.function_at(*index),
                reader: origin.reader,
            })
        })
        .collect();
    locks.sort_unstable_by_key(|lock| (lock.test.start, lock.checked.start));
    locks
}
