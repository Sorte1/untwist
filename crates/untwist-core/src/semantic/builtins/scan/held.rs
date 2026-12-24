use oxc_ast::ast::*;
use oxc_ast_visit::{walk_js, VisitJs};
use oxc_semantic::Scoping;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};

use super::keys::{literal_text, ConstKeys};
use super::reach::{member_of, Key};
use super::DEFINERS;

pub(super) type HeldValues = FxHashMap<SymbolId, Held>;

#[derive(Default)]
pub(super) struct Held {
    pub(super) definers: Vec<&'static str>,
    pub(super) names: Vec<String>,
    links: Vec<SymbolId>,
}

#[derive(Clone, Copy)]
pub(super) struct Facts<'s> {
    pub(super) scoping: &'s Scoping,
    pub(super) consts: &'s ConstKeys,
}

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

pub(super) fn held_values(program: &Program<'_>, facts: Facts<'_>) -> HeldValues {
    let mut found = Values {
        facts,
        values: HeldValues::default(),
    };
    found.visit_program(program);
    found.values
}

impl Facts<'_> {
    fn symbol_of(&self, id: &IdentifierReference<'_>) -> Option<SymbolId> {
        id.reference_id
            .get()
            .and_then(|reference| self.scoping.get_reference(reference).symbol_id())
    }

    fn key_text(&self, key: &Expression<'_>) -> Option<String> {
        literal_text(key).or_else(|| match key.without_parentheses() {
            Expression::Identifier(id) => self
                .symbol_of(id)
                .and_then(|symbol| self.consts.get(&symbol).cloned()),
            _ => None,
        })
    }

    fn property_name(&self, key: &PropertyKey<'_>) -> Option<String> {
        match key.static_name() {
            Some(name) => name.as_str().map(str::to_string),
            None => key.as_expression().and_then(|key| self.key_text(key)),
        }
    }
}

impl Held {
    pub(super) fn of(expression: &Expression<'_>, facts: Facts<'_>) -> Self {
        let mut held = Self::default();
        held.add(expression, facts);
        held
    }

    fn is_empty(&self) -> bool {
        self.definers.is_empty() && self.names.is_empty() && self.links.is_empty()
    }

    fn join(&mut self, other: Self) {
        self.definers.extend(other.definers);
        self.names.extend(other.names);
        self.links.extend(other.links);
    }

    pub(super) fn add(&mut self, expression: &Expression<'_>, facts: Facts<'_>) {
        match expression.without_parentheses() {
            Expression::Identifier(id) => self.links.extend(facts.symbol_of(id)),
            Expression::SequenceExpression(sequence) => {
                if let Some(last) = sequence.expressions.last() {
                    self.add(last, facts);
                }
            }
            Expression::ConditionalExpression(choice) => {
                self.add(&choice.consequent, facts);
                self.add(&choice.alternate, facts);
            }
            Expression::LogicalExpression(logical) => {
                self.add(&logical.left, facts);
                self.add(&logical.right, facts);
            }
            Expression::AssignmentExpression(assignment) => self.add(&assignment.right, facts),
            Expression::ObjectExpression(object) => self.add_object(object, facts),
            Expression::ArrayExpression(array) => self.add_array(array, facts),
            other => self.definers.extend(definer_named(other)),
        }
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
            match element {
                ArrayExpressionElement::SpreadElement(spread) => self.add(&spread.argument, facts),
                other => {
                    if let Some(element) = other.as_expression() {
                        self.add(element, facts);
                    }
                }
            }
        }
    }

    pub(super) fn follow(mut self, values: &HeldValues) -> Self {
        let mut seen = FxHashSet::default();
        while let Some(symbol) = self.links.pop() {
            if !seen.insert(symbol) {
                continue;
            }
            if let Some(held) = values.get(&symbol) {
                self.definers.extend(&held.definers);
                self.names.extend(held.names.iter().cloned());
                self.links.extend(&held.links);
            }
        }
        self
    }

    pub(super) fn has_links(&self) -> bool {
        !self.links.is_empty()
    }
}

struct Values<'s> {
    facts: Facts<'s>,
    values: HeldValues,
}

impl Values<'_> {
    fn hold(&mut self, symbol: Option<SymbolId>, held: Held) {
        if let Some(symbol) = symbol.filter(|_| !held.is_empty()) {
            self.values.entry(symbol).or_default().join(held);
        }
    }

    fn hold_member(&mut self, target: &MemberExpression<'_>) {
        let Expression::Identifier(id) = target.object().without_parentheses() else {
            return;
        };
        let name = match target {
            MemberExpression::StaticMemberExpression(member) => {
                Some(member.property.name.to_string())
            }
            MemberExpression::ComputedMemberExpression(member) => {
                self.facts.key_text(&member.expression)
            }
            MemberExpression::PrivateFieldExpression(_) => None,
        };
        let held = Held {
            names: name.into_iter().collect(),
            ..Held::default()
        };
        self.hold(self.facts.symbol_of(id), held);
    }
}

impl<'a> VisitJs<'a> for Values<'_> {
    fn visit_variable_declarator(&mut self, it: &VariableDeclarator<'a>) {
        if let (BindingPattern::BindingIdentifier(id), Some(init)) = (&it.id, &it.init) {
            self.hold(id.symbol_id.get(), Held::of(init, self.facts));
        }
        walk_js::walk_variable_declarator(self, it);
    }

    fn visit_assignment_expression(&mut self, it: &AssignmentExpression<'a>) {
        if let AssignmentTarget::AssignmentTargetIdentifier(id) = &it.left {
            self.hold(self.facts.symbol_of(id), Held::of(&it.right, self.facts));
        } else if let Some(member) = it.left.as_member_expression() {
            self.hold_member(member);
        }
        walk_js::walk_assignment_expression(self, it);
    }
}
