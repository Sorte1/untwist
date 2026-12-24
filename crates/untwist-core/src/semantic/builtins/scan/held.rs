use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_syntax::symbol::{SymbolFlags, SymbolId};
use rustc_hash::{FxHashMap, FxHashSet};

use super::definers::{each_value, exact_definer, symbol_of, ExactDefiners};
use super::keys::{key_text, ConstKeys};
use super::named::{has_literal_descriptors, is_plain_literal, ASSIGN, DEFINE_PROPERTIES};
use super::reach::{key_of, Key};
use crate::visit_js::{walk_js, VisitJs};

#[derive(Default)]
pub(super) struct HeldNames {
    names: FxHashMap<SymbolId, Names>,
    literals: FxHashMap<SymbolId, Literal>,
    given: FxHashMap<SymbolId, usize>,
}

#[derive(Clone, Copy)]
struct Literal {
    describes: bool,
}

#[derive(Default)]
pub(super) struct Names {
    names: Vec<String>,
    links: Vec<SymbolId>,
}

#[derive(Clone, Copy)]
pub(super) struct Facts<'s> {
    pub(super) scoping: &'s Scoping,
    pub(super) consts: &'s ConstKeys,
    pub(super) exact: &'s ExactDefiners,
}

pub(super) fn held_names(program: &Program<'_>, facts: Facts<'_>) -> HeldNames {
    let mut found = Holders {
        facts,
        held: HeldNames::default(),
    };
    found.visit_program(program);
    found.held
}

impl Facts<'_> {
    fn key_text(&self, key: &Expression<'_>) -> Option<String> {
        key_text(key, self.scoping, self.consts)
    }

    fn property_name(&self, key: &PropertyKey<'_>) -> Option<String> {
        match key.static_name() {
            Some(name) => name.as_str().map(str::to_string),
            None => key.as_expression().and_then(|key| self.key_text(key)),
        }
    }
}

impl Names {
    pub(super) fn of(expression: &Expression<'_>, facts: Facts<'_>) -> Self {
        let mut names = Self::default();
        names.add(expression, facts);
        names
    }

    fn add(&mut self, expression: &Expression<'_>, facts: Facts<'_>) {
        each_value(expression, &mut |value| match value {
            Expression::Identifier(id) => self.links.extend(symbol_of(facts.scoping, id)),
            Expression::ObjectExpression(object) => self.add_object(object, facts),
            Expression::ArrayExpression(array) => self.add_array(array, facts),
            _ => {}
        });
    }

    fn add_object(&mut self, object: &ObjectExpression<'_>, facts: Facts<'_>) {
        for property in &object.properties {
            match property {
                ObjectPropertyKind::ObjectProperty(property) => {
                    self.names.extend(facts.property_name(&property.key));
                }
                ObjectPropertyKind::SpreadProperty(spread) => self.add(&spread.argument, facts),
            }
        }
    }

    fn add_array(&mut self, array: &ArrayExpression<'_>, facts: Facts<'_>) {
        for element in &array.elements {
            let element = match element {
                ArrayExpressionElement::SpreadElement(spread) => Some(&spread.argument),
                other => other.as_expression(),
            };
            if let Some(element) = element {
                self.add(element, facts);
            }
        }
    }

    pub(super) fn has_links(&self) -> bool {
        !self.links.is_empty()
    }

    pub(super) fn known(self) -> Vec<String> {
        self.names
    }

    pub(super) fn follow(self, held: &HeldNames) -> Vec<String> {
        let Self {
            mut names,
            mut links,
        } = self;
        let mut seen = FxHashSet::default();
        while let Some(symbol) = links.pop() {
            if !seen.insert(symbol) {
                continue;
            }
            if let Some(found) = held.names.get(&symbol) {
                names.extend(found.names.iter().cloned());
                links.extend(&found.links);
            }
        }
        names
    }
}

impl HeldNames {
    pub(super) fn is_unchanged_literal(
        &self,
        symbol: SymbolId,
        method: &str,
        scoping: &Scoping,
    ) -> bool {
        let given = self.given.get(&symbol).copied().unwrap_or(0);
        self.literals
            .get(&symbol)
            .is_some_and(|literal| method == ASSIGN || literal.describes)
            && given == scoping.get_resolved_reference_ids(symbol).len()
    }
}

struct Holders<'s> {
    facts: Facts<'s>,
    held: HeldNames,
}

impl Holders<'_> {
    fn hold(&mut self, symbol: Option<SymbolId>, value: &Expression<'_>) {
        if let Some(symbol) = symbol {
            self.held
                .names
                .entry(symbol)
                .or_default()
                .add(value, self.facts);
        }
    }

    fn note_literal(&mut self, symbol: Option<SymbolId>, init: &Expression<'_>) {
        let constant = symbol.filter(|symbol| {
            self.facts
                .scoping
                .symbol_flags(*symbol)
                .contains(SymbolFlags::ConstVariable)
        });
        if let Some(symbol) = constant.filter(|_| is_plain_literal(init)) {
            let describes = has_literal_descriptors(init);
            self.held.literals.insert(symbol, Literal { describes });
        }
    }

    fn note_sources(&mut self, call: &CallExpression<'_>) {
        let copies = exact_definer(&call.callee, self.facts.scoping, self.facts.exact)
            .is_some_and(|method| [ASSIGN, DEFINE_PROPERTIES].contains(&method));
        if !copies {
            return;
        }
        for source in call.arguments.iter().skip(1) {
            let Some(Expression::Identifier(id)) =
                source.as_expression().map(Expression::without_parentheses)
            else {
                continue;
            };
            if let Some(symbol) = symbol_of(self.facts.scoping, id) {
                *self.held.given.entry(symbol).or_default() += 1;
            }
        }
    }

    fn hold_member(&mut self, target: &MemberExpression<'_>) {
        let Expression::Identifier(id) = target.object().without_parentheses() else {
            return;
        };
        let key = match target {
            MemberExpression::StaticMemberExpression(member) => {
                Key::Name(member.property.name.as_str())
            }
            MemberExpression::ComputedMemberExpression(member) => key_of(&member.expression),
            MemberExpression::PrivateFieldExpression(_) => return,
        };
        let name = match key {
            Key::Name(name) => Some(name.to_string()),
            Key::Unknown(key) => self.facts.key_text(key),
            Key::Other => None,
        };
        if let Some(symbol) = symbol_of(self.facts.scoping, id) {
            self.held
                .names
                .entry(symbol)
                .or_default()
                .names
                .extend(name);
        }
    }
}

impl<'a> VisitJs<'a> for Holders<'_> {
    crate::hooks!(
        visit_variable_declarator,
        visit_assignment_expression,
        visit_call_expression
    );

    fn visit_variable_declarator(&mut self, it: &VariableDeclarator<'a>) {
        if let (BindingPattern::BindingIdentifier(id), Some(init)) = (&it.id, &it.init) {
            self.hold(id.symbol_id.get(), init);
            self.note_literal(id.symbol_id.get(), init);
        }
        walk_js::walk_variable_declarator(self, it);
    }

    fn visit_assignment_expression(&mut self, it: &AssignmentExpression<'a>) {
        if let AssignmentTarget::AssignmentTargetIdentifier(id) = &it.left {
            self.hold(symbol_of(self.facts.scoping, id), &it.right);
        } else if let Some(member) = it.left.as_member_expression() {
            self.hold_member(member);
        }
        walk_js::walk_assignment_expression(self, it);
    }

    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        self.note_sources(it);
        walk_js::walk_call_expression(self, it);
    }
}
