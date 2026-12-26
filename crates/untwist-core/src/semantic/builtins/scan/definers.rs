use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::FxHashMap;

use super::reach::{member_of, Key};
use super::DEFINERS;
use crate::visit_js::{walk_js, VisitJs};

pub(super) type DefinerHolders = FxHashMap<SymbolId, Vec<&'static str>>;

pub(super) type ExactDefiners = FxHashMap<SymbolId, &'static str>;

pub(super) fn definer_named(callee: &Expression<'_>) -> Option<&'static str> {
    let (object, Key::Name(name)) = member_of(callee)? else {
        return None;
    };
    let owner = match object.without_parentheses() {
        Expression::Identifier(id) => id.name.as_str(),
        other => match member_of(other)? {
            (_, Key::Name(name)) => name,
            _ => return None,
        },
    };
    DEFINERS
        .iter()
        .find(|(definer, method)| *definer == owner && *method == name)
        .map(|(_, method)| *method)
}

pub(super) fn owns_a_definer(name: &str) -> bool {
    DEFINERS.iter().any(|(owner, _)| *owner == name)
}

struct DefinerReads {
    found: bool,
}

impl<'a> VisitJs<'a> for DefinerReads {
    crate::hooks!(visit_expression);

    fn visit_expression(&mut self, it: &Expression<'a>) {
        self.found = self.found || definer_named(it).is_some();
        if !self.found {
            walk_js::walk_expression(self, it);
        }
    }
}

pub(super) fn names_a_definer(program: &Program<'_>) -> bool {
    let mut reads = DefinerReads { found: false };
    reads.visit_program(program);
    reads.found
}

pub(super) fn symbol_of(scoping: &Scoping, id: &IdentifierReference<'_>) -> Option<SymbolId> {
    id.reference_id
        .get()
        .and_then(|reference| scoping.get_reference(reference).symbol_id())
}

pub(super) fn each_value<'e, 'a>(
    expression: &'e Expression<'a>,
    take: &mut dyn FnMut(&'e Expression<'a>),
) {
    match expression.without_parentheses() {
        Expression::SequenceExpression(sequence) => {
            if let Some(last) = sequence.expressions.last() {
                each_value(last, take);
            }
        }
        Expression::ConditionalExpression(choice) => {
            each_value(&choice.consequent, take);
            each_value(&choice.alternate, take);
        }
        Expression::LogicalExpression(logical) => {
            each_value(&logical.left, take);
            each_value(&logical.right, take);
        }
        Expression::AssignmentExpression(assignment) => each_value(&assignment.right, take),
        value => take(value),
    }
}

pub(super) fn exact_definer(
    callee: &Expression<'_>,
    scoping: &Scoping,
    exact: &ExactDefiners,
) -> Option<&'static str> {
    match callee.without_parentheses() {
        Expression::SequenceExpression(sequence) => sequence
            .expressions
            .last()
            .and_then(|last| exact_definer(last, scoping, exact)),
        Expression::Identifier(id) => {
            symbol_of(scoping, id).and_then(|symbol| exact.get(&symbol).copied())
        }
        Expression::StaticMemberExpression(member) => {
            let Expression::Identifier(owner) = member.object.without_parentheses() else {
                return None;
            };
            definer_named(callee).filter(|_| symbol_of(scoping, owner).is_none())
        }
        _ => None,
    }
}

#[derive(Default)]
pub(super) struct FoundDefiners {
    held: DefinerHolders,
    links: Vec<(SymbolId, SymbolId)>,
    pub(super) exact: ExactDefiners,
}

impl FoundDefiners {
    pub(super) fn hold(&mut self, holder: SymbolId, value: &Expression<'_>, scoping: &Scoping) {
        each_value(value, &mut |value| {
            if let Expression::Identifier(id) = value {
                self.links
                    .extend(symbol_of(scoping, id).map(|source| (holder, source)));
            } else if let Some(method) = definer_named(value) {
                self.held.entry(holder).or_default().push(method);
            }
        });
    }

    pub(super) fn close(mut self) -> (DefinerHolders, ExactDefiners) {
        let mut changed = !self.held.is_empty();
        while changed {
            changed = false;
            for (holder, source) in &self.links {
                let given = self.held.get(source).cloned().unwrap_or_default();
                for method in given {
                    let held = self.held.entry(*holder).or_default();
                    if !held.contains(&method) {
                        held.push(method);
                        changed = true;
                    }
                }
            }
        }
        (self.held, self.exact)
    }
}
