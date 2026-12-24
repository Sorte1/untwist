use oxc_ast::ast::*;
use oxc_ast_visit::{walk_js, VisitJs};
use oxc_semantic::Scoping;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};

use super::definers::{each_value, symbol_of};
use super::keys::{literal_text, ConstKeys};

pub(super) type HeldNames = FxHashMap<SymbolId, Names>;

#[derive(Default)]
pub(super) struct Names {
    names: Vec<String>,
    links: Vec<SymbolId>,
}

#[derive(Clone, Copy)]
pub(super) struct Facts<'s> {
    pub(super) scoping: &'s Scoping,
    pub(super) consts: &'s ConstKeys,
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
        literal_text(key).or_else(|| match key.without_parentheses() {
            Expression::Identifier(id) => {
                symbol_of(self.scoping, id).and_then(|symbol| self.consts.get(&symbol).cloned())
            }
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
            if let Some(found) = held.get(&symbol) {
                names.extend(found.names.iter().cloned());
                links.extend(&found.links);
            }
        }
        names
    }
}

struct Holders<'s> {
    facts: Facts<'s>,
    held: HeldNames,
}

impl Holders<'_> {
    fn hold(&mut self, symbol: Option<SymbolId>, value: &Expression<'_>) {
        if let Some(symbol) = symbol {
            self.held.entry(symbol).or_default().add(value, self.facts);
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
        if let Some(symbol) = symbol_of(self.facts.scoping, id) {
            self.held.entry(symbol).or_default().names.extend(name);
        }
    }
}

impl<'a> VisitJs<'a> for Holders<'_> {
    fn visit_variable_declarator(&mut self, it: &VariableDeclarator<'a>) {
        if let (BindingPattern::BindingIdentifier(id), Some(init)) = (&it.id, &it.init) {
            self.hold(id.symbol_id.get(), init);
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
}
