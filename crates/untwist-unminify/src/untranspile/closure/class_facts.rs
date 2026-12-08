use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_span::{GetSpan, Span};
use oxc_syntax::operator::UnaryOperator;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::FxHashSet;
use untwist_core::visit_js::{walk_js, VisitJs};

use super::class_shape::unresolved;

const ALLOWED_REFLECTION: [&str; 3] = ["getPrototypeOf", "defineProperties", "get"];

pub struct Ref {
    pub symbol: SymbolId,
    pub at: usize,
    pub inside: Option<SymbolId>,
}

#[derive(Default)]
pub struct Facts {
    pub refs: Vec<Ref>,
    pub proto_written: FxHashSet<SymbolId>,
    pub called: FxHashSet<SymbolId>,
    pub call_sites: Vec<(SymbolId, Span)>,
    pub listed: FxHashSet<SymbolId>,
    pub enumerates: bool,
    pub super_read: bool,
}

struct Gather<'c, 's> {
    candidates: &'c FxHashSet<SymbolId>,
    scoping: &'s Scoping,
    super_name: &'c str,
    at: usize,
    inside: Option<SymbolId>,
    facts: Facts,
}

pub fn gather(
    program: &Program<'_>,
    candidates: &FxHashSet<SymbolId>,
    skipped: &FxHashSet<Span>,
    super_name: &str,
    scoping: &Scoping,
) -> Facts {
    let mut gather = Gather {
        candidates,
        scoping,
        super_name,
        at: 0,
        inside: None,
        facts: Facts::default(),
    };
    for (at, statement) in program.body.iter().enumerate() {
        if skipped.contains(&statement.span()) {
            continue;
        }
        gather.at = at;
        gather.inside = match statement {
            Statement::FunctionDeclaration(function) => {
                function.id.as_ref().and_then(|id| id.symbol_id.get())
            }
            _ => None,
        };
        gather.visit_statement(statement);
    }
    gather.facts
}

impl Gather<'_, '_> {
    fn candidate(&self, expression: &Expression<'_>) -> Option<SymbolId> {
        let Expression::Identifier(id) = expression.without_parentheses() else {
            return None;
        };
        let symbol = self
            .scoping
            .get_reference(id.reference_id.get()?)
            .symbol_id()?;
        self.candidates.contains(&symbol).then_some(symbol)
    }

    fn rooted(&self, expression: &Expression<'_>) -> Option<SymbolId> {
        match expression.without_parentheses() {
            Expression::StaticMemberExpression(member)
                if member.property.name.as_str() == "prototype" =>
            {
                self.candidate(&member.object)
            }
            other => self.candidate(other),
        }
    }

    fn prototype_target(&self, target: &SimpleAssignmentTarget<'_>) -> Option<SymbolId> {
        match target {
            SimpleAssignmentTarget::StaticMemberExpression(member)
                if member.property.name.as_str() == "prototype" =>
            {
                self.candidate(&member.object)
            }
            SimpleAssignmentTarget::ComputedMemberExpression(member) => {
                let literal = matches!(&member.expression,
                    Expression::StringLiteral(key) if key.value.as_str() != Some("prototype"));
                if literal {
                    None
                } else {
                    self.candidate(&member.object)
                }
            }
            _ => None,
        }
    }

    fn reflection(&mut self, call: &CallExpression<'_>) {
        let Expression::StaticMemberExpression(callee) = call.callee.without_parentheses() else {
            return;
        };
        let reflective = matches!(callee.object.without_parentheses(),
            Expression::Identifier(id)
                if matches!(id.name.as_str(), "Object" | "Reflect") && unresolved(id, self.scoping));
        if !reflective || ALLOWED_REFLECTION.contains(&callee.property.name.as_str()) {
            return;
        }
        for argument in &call.arguments {
            let symbol = match argument {
                Argument::SpreadElement(spread) => self.rooted(&spread.argument),
                other => other
                    .as_expression()
                    .and_then(|expression| self.rooted(expression)),
            };
            if let Some(symbol) = symbol {
                self.facts.listed.insert(symbol);
            }
        }
    }

    fn calls(&mut self, call: &CallExpression<'_>) {
        if let Some(symbol) = self.candidate(&call.callee) {
            self.facts.called.insert(symbol);
            return;
        }
        let Expression::StaticMemberExpression(callee) = call.callee.without_parentheses() else {
            return;
        };
        if matches!(callee.property.name.as_str(), "call" | "apply" | "bind") {
            if let Some(symbol) = self.candidate(&callee.object) {
                self.facts.call_sites.push((symbol, call.span));
            }
        }
    }
}

impl<'a> VisitJs<'a> for Gather<'_, '_> {
    untwist_core::hooks!(
        visit_identifier_reference,
        visit_assignment_expression,
        visit_unary_expression,
        visit_update_expression,
        visit_call_expression,
        visit_tagged_template_expression,
        visit_for_in_statement,
        visit_spread_element,
        visit_static_member_expression,
    );

    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        let symbol = it
            .reference_id
            .get()
            .and_then(|reference| self.scoping.get_reference(reference).symbol_id());
        if let Some(symbol) = symbol.filter(|symbol| self.candidates.contains(symbol)) {
            self.facts.refs.push(Ref {
                symbol,
                at: self.at,
                inside: self.inside,
            });
        }
    }

    fn visit_assignment_expression(&mut self, it: &AssignmentExpression<'a>) {
        if let Some(target) = it.left.as_simple_assignment_target() {
            if let Some(symbol) = self.prototype_target(target) {
                self.facts.proto_written.insert(symbol);
            }
        }
        walk_js::walk_assignment_expression(self, it);
    }

    fn visit_unary_expression(&mut self, it: &UnaryExpression<'a>) {
        if it.operator == UnaryOperator::Delete {
            if let Expression::StaticMemberExpression(member) = it.argument.without_parentheses() {
                if let Some(symbol) = self.candidate(&member.object) {
                    self.facts.proto_written.insert(symbol);
                }
            }
            if let Expression::ComputedMemberExpression(member) = it.argument.without_parentheses()
            {
                if let Some(symbol) = self.candidate(&member.object) {
                    self.facts.proto_written.insert(symbol);
                }
            }
        }
        walk_js::walk_unary_expression(self, it);
    }

    fn visit_update_expression(&mut self, it: &UpdateExpression<'a>) {
        if let Some(symbol) = self.prototype_target(&it.argument) {
            self.facts.proto_written.insert(symbol);
        }
        walk_js::walk_update_expression(self, it);
    }

    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        self.calls(it);
        self.reflection(it);
        walk_js::walk_call_expression(self, it);
    }

    fn visit_tagged_template_expression(&mut self, it: &TaggedTemplateExpression<'a>) {
        if let Some(symbol) = self.candidate(&it.tag) {
            self.facts.called.insert(symbol);
        }
        walk_js::walk_tagged_template_expression(self, it);
    }

    fn visit_for_in_statement(&mut self, it: &ForInStatement<'a>) {
        self.facts.enumerates = true;
        walk_js::walk_for_in_statement(self, it);
    }

    fn visit_spread_element(&mut self, it: &SpreadElement<'a>) {
        if let Some(symbol) = self.rooted(&it.argument) {
            self.facts.listed.insert(symbol);
        }
        walk_js::walk_spread_element(self, it);
    }

    fn visit_static_member_expression(&mut self, it: &StaticMemberExpression<'a>) {
        if it.property.name.as_str() == self.super_name {
            let constructor = matches!(it.object.without_parentheses(),
                Expression::StaticMemberExpression(object) if object.property.name.as_str() == "constructor");
            self.facts.super_read |= constructor || self.candidate(&it.object).is_some();
        }
        walk_js::walk_static_member_expression(self, it);
    }
}
