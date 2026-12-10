use std::cell::RefCell;

use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_syntax::operator::AssignmentOperator;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::FxHashMap;

use super::prints;

pub struct Prototypes<'s> {
    scoping: &'s Scoping,
    declared: RefCell<FxHashMap<SymbolId, bool>>,
}

impl<'s> Prototypes<'s> {
    pub fn new(scoping: &'s Scoping) -> Self {
        Prototypes {
            scoping,
            declared: RefCell::new(FxHashMap::default()),
        }
    }

    fn constant_function(&self, symbol: SymbolId) -> bool {
        let scoping = self.scoping;
        if let Some(known) = self.declared.borrow().get(&symbol) {
            return *known;
        }
        let fits = scoping.symbol_flags(symbol).is_function()
            && scoping.symbol_redeclarations(symbol).is_empty()
            && !scoping
                .get_resolved_references(symbol)
                .any(|reference| reference.is_write());
        self.declared.borrow_mut().insert(symbol, fits);
        fits
    }

    fn declared_function(&self, expression: &Expression<'_>) -> bool {
        let Expression::Identifier(id) = expression.without_parentheses() else {
            return false;
        };
        id.reference_id
            .get()
            .and_then(|reference| self.scoping.get_reference(reference).symbol_id())
            .is_some_and(|symbol| self.constant_function(symbol))
    }

    fn on_prototype(&self, object: &Expression<'_>) -> bool {
        matches!(object.without_parentheses(),
            Expression::StaticMemberExpression(prototype)
                if prototype.property.name.as_str() == "prototype"
                    && self.declared_function(&prototype.object))
    }

    fn prototype_member(&self, expression: &Expression<'_>) -> bool {
        match expression.without_parentheses() {
            Expression::StaticMemberExpression(member) => self.on_prototype(&member.object),
            Expression::ComputedMemberExpression(member) => {
                matches!(member.expression, Expression::StringLiteral(_))
                    && self.on_prototype(&member.object)
            }
            _ => false,
        }
    }

    fn prototype_method(&self, statement: &Statement<'_>) -> bool {
        let Statement::ExpressionStatement(statement) = statement else {
            return false;
        };
        let Expression::AssignmentExpression(assign) = statement.expression.without_parentheses()
        else {
            return false;
        };
        let target = match &assign.left {
            AssignmentTarget::StaticMemberExpression(member) => self.on_prototype(&member.object),
            AssignmentTarget::ComputedMemberExpression(member) => {
                matches!(member.expression, Expression::StringLiteral(_))
                    && self.on_prototype(&member.object)
            }
            _ => false,
        };
        let value = matches!(
            assign.right.without_parentheses(),
            Expression::FunctionExpression(_)
        ) || self.prototype_member(&assign.right);
        assign.operator == AssignmentOperator::Assign && target && value
    }

    pub fn known_statement(&self, statement: &Statement<'_>) -> bool {
        if self.prototype_method(statement) {
            return true;
        }
        let scoping = self.scoping;
        let print = super::super::fingerprint::of_statement(
            statement,
            scoping.root_scope_id(),
            scoping,
            prints::CAP,
        );
        if let Some(print) = &print {
            prints::record(|| format!("statement {:#034x} tokens {}", print.hash, print.tokens));
        }
        print.is_some_and(|print| prints::inert(print.hash))
    }
}
