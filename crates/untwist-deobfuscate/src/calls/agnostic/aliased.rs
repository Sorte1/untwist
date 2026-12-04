use oxc_ast::ast::*;
use oxc_ast_visit::{walk_js, VisitJs};
use oxc_semantic::Scoping;
use oxc_span::{GetSpan, Span};
use oxc_syntax::operator::{BinaryOperator, UnaryOperator};
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};

use super::bootstrap::{key_name, Resolve};
use super::sites::span_key;

const OPAQUE_KEYS: [&str; 3] = ["call", "apply", "bind"];

struct Candidates {
    reads: FxHashMap<SymbolId, Span>,
}

impl<'a> VisitJs<'a> for Candidates {
    fn visit_variable_declarator(&mut self, it: &VariableDeclarator<'a>) {
        if let (BindingPattern::BindingIdentifier(id), Some(init)) = (&it.id, &it.init) {
            let read = init.without_parentheses();
            if let (Some(symbol), Some(_)) = (id.symbol_id.get(), read.as_member_expression()) {
                self.reads.insert(symbol, read.span());
            }
        }
        walk_js::walk_variable_declarator(self, it);
    }
}

struct Uses<'s> {
    scoping: &'s Scoping,
    resolve: Resolve<'s>,
    watched: &'s FxHashMap<SymbolId, Span>,
    clear: FxHashMap<SymbolId, usize>,
    spoiled: FxHashSet<SymbolId>,
}

impl Uses<'_> {
    fn symbol(&self, expr: &Expression<'_>) -> Option<SymbolId> {
        let Expression::Identifier(id) = expr.without_parentheses() else {
            return None;
        };
        let reference = self.scoping.get_reference(id.reference_id.get()?);
        reference
            .symbol_id()
            .filter(|symbol| self.watched.contains_key(symbol))
    }

    fn spoil(&mut self, member: Option<&MemberExpression<'_>>) {
        if let Some(symbol) = member.and_then(|member| self.symbol(member.object())) {
            self.spoiled.insert(symbol);
        }
    }

    fn cleared(&mut self, expr: &Expression<'_>) {
        if let Some(symbol) = self.symbol(expr) {
            *self.clear.entry(symbol).or_default() += 1;
        }
    }
}

fn plain_read(member: &MemberExpression<'_>, resolve: Resolve<'_>) -> bool {
    key_name(member, resolve).is_some_and(|key| !OPAQUE_KEYS.contains(&key.as_ref()))
}

impl<'a> VisitJs<'a> for Uses<'_> {
    fn visit_member_expression(&mut self, it: &MemberExpression<'a>) {
        if plain_read(it, self.resolve) {
            self.cleared(it.object());
        }
        walk_js::walk_member_expression(self, it);
    }

    fn visit_simple_assignment_target(&mut self, it: &SimpleAssignmentTarget<'a>) {
        self.spoil(it.as_member_expression());
        walk_js::walk_simple_assignment_target(self, it);
    }

    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        self.spoil(it.callee.without_parentheses().as_member_expression());
        walk_js::walk_call_expression(self, it);
    }

    fn visit_new_expression(&mut self, it: &NewExpression<'a>) {
        self.spoil(it.callee.without_parentheses().as_member_expression());
        walk_js::walk_new_expression(self, it);
    }

    fn visit_tagged_template_expression(&mut self, it: &TaggedTemplateExpression<'a>) {
        self.spoil(it.tag.without_parentheses().as_member_expression());
        walk_js::walk_tagged_template_expression(self, it);
    }

    fn visit_binary_expression(&mut self, it: &BinaryExpression<'a>) {
        let strict = matches!(
            it.operator,
            BinaryOperator::StrictEquality | BinaryOperator::StrictInequality
        );
        let loose = it.operator.is_equality() && (nullish(&it.left) || nullish(&it.right));
        if strict || loose {
            self.cleared(&it.left);
            self.cleared(&it.right);
        }
        walk_js::walk_binary_expression(self, it);
    }

    fn visit_unary_expression(&mut self, it: &UnaryExpression<'a>) {
        match it.operator {
            UnaryOperator::Typeof | UnaryOperator::LogicalNot | UnaryOperator::Void => {
                self.cleared(&it.argument);
            }
            UnaryOperator::Delete => {
                self.spoil(it.argument.without_parentheses().as_member_expression());
            }
            _ => {}
        }
        walk_js::walk_unary_expression(self, it);
    }
}

fn nullish(expr: &Expression<'_>) -> bool {
    match expr.without_parentheses() {
        Expression::NullLiteral(_) => true,
        Expression::Identifier(id) => id.name == "undefined",
        Expression::UnaryExpression(unary) => {
            unary.operator == UnaryOperator::Void && unary.argument.is_literal()
        }
        _ => false,
    }
}

fn local(scoping: &Scoping, symbol: SymbolId) -> bool {
    scoping.symbol_scope_id(symbol) != scoping.root_scope_id()
        && !super::rebound(scoping, symbol)
        && !scoping.get_resolved_reference_ids(symbol).is_empty()
}

pub(super) fn contained_reads(
    program: &Program<'_>,
    scoping: &Scoping,
    resolve: Resolve<'_>,
) -> FxHashSet<u64> {
    if untwist_core::semantic::scope_hazard(scoping).is_some() {
        return FxHashSet::default();
    }
    let mut candidates = Candidates {
        reads: FxHashMap::default(),
    };
    candidates.visit_program(program);
    candidates.reads.retain(|symbol, _| local(scoping, *symbol));
    if candidates.reads.is_empty() {
        return FxHashSet::default();
    }
    let mut uses = Uses {
        scoping,
        resolve,
        watched: &candidates.reads,
        clear: FxHashMap::default(),
        spoiled: FxHashSet::default(),
    };
    uses.visit_program(program);
    candidates
        .reads
        .iter()
        .filter(|(symbol, _)| {
            !uses.spoiled.contains(*symbol)
                && uses.clear.get(*symbol).copied()
                    == Some(scoping.get_resolved_reference_ids(**symbol).len())
        })
        .map(|(_, span)| span_key(*span))
        .collect()
}
