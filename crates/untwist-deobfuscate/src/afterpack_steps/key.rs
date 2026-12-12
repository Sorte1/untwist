use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_syntax::scope::ScopeId;
use oxc_syntax::symbol::{SymbolFlags, SymbolId};
use rustc_hash::FxHashSet;

use crate::bindings::resolved_symbol;

const GLOBAL: &str = "globalThis";
const GLOBAL_NUMBERS: [&str; 3] = ["NaN", "Infinity", "undefined"];
const MAX_DEPTH: u32 = 64;

struct Key<'s> {
    scoping: &'s Scoping,
    scope: ScopeId,
    declared: FxHashSet<SymbolId>,
}

fn arithmetic(operator: BinaryOperator) -> bool {
    !matches!(
        operator,
        BinaryOperator::In
            | BinaryOperator::Instanceof
            | BinaryOperator::Equality
            | BinaryOperator::Inequality
    )
}

fn global_number(member: &StaticMemberExpression<'_>, scoping: &Scoping) -> bool {
    let unbound_global = matches!(member.object.without_parentheses(), Expression::Identifier(id)
        if id.name == GLOBAL && resolved_symbol(id, scoping).is_none());
    unbound_global && GLOBAL_NUMBERS.contains(&member.property.name.as_str())
}

impl Key<'_> {
    fn local(&self, symbol: SymbolId) -> bool {
        let flags = self.scoping.symbol_flags(symbol);
        self.scoping.symbol_scope_id(symbol) == self.scope
            && flags
                .intersects(SymbolFlags::FunctionScopedVariable | SymbolFlags::BlockScopedVariable)
            && !flags.intersects(SymbolFlags::Function | SymbolFlags::Class)
    }

    fn known(&self, id: &IdentifierReference<'_>) -> Option<SymbolId> {
        resolved_symbol(id, self.scoping).filter(|symbol| self.declared.contains(symbol))
    }

    fn inert(&self, expr: &Expression<'_>, depth: u32) -> bool {
        if depth > MAX_DEPTH {
            return false;
        }
        let next = depth + 1;
        match expr.without_parentheses() {
            Expression::NumericLiteral(_) => true,
            Expression::Identifier(id) => self.known(id).is_some(),
            Expression::StaticMemberExpression(member) => global_number(member, self.scoping),
            Expression::UnaryExpression(unary) => {
                unary.operator != UnaryOperator::Delete
                    && unary.operator != UnaryOperator::Typeof
                    && self.inert(&unary.argument, next)
            }
            Expression::BinaryExpression(binary) => {
                arithmetic(binary.operator)
                    && self.inert(&binary.left, next)
                    && self.inert(&binary.right, next)
            }
            _ => false,
        }
    }

    fn declaration(&mut self, declaration: &VariableDeclaration<'_>) -> bool {
        let mut symbols = Vec::new();
        for declarator in &declaration.declarations {
            let BindingPattern::BindingIdentifier(id) = &declarator.id else {
                return false;
            };
            let Some(symbol) = id.symbol_id.get().filter(|symbol| self.local(*symbol)) else {
                return false;
            };
            if !declarator
                .init
                .as_ref()
                .is_some_and(|init| self.inert(init, 0))
            {
                return false;
            }
            symbols.push(symbol);
            self.declared.insert(symbol);
        }
        !symbols.is_empty()
    }

    fn assignment(&self, statement: &ExpressionStatement<'_>) -> bool {
        let Expression::AssignmentExpression(assignment) = &statement.expression else {
            return false;
        };
        let AssignmentTarget::AssignmentTargetIdentifier(target) = &assignment.left else {
            return false;
        };
        let writable = self.known(target).is_some_and(|symbol| {
            !self
                .scoping
                .symbol_flags(symbol)
                .contains(SymbolFlags::ConstVariable)
        });
        writable
            && assignment.operator == AssignmentOperator::Assign
            && self.inert(&assignment.right, 0)
    }

    fn statement(&mut self, statement: &Statement<'_>) -> bool {
        match statement {
            Statement::VariableDeclaration(declaration) => self.declaration(declaration),
            Statement::ExpressionStatement(expression) => self.assignment(expression),
            _ => false,
        }
    }
}

pub(super) fn prelude_len(
    statements: &[Statement<'_>],
    scoping: &Scoping,
    scope: ScopeId,
) -> usize {
    let mut key = Key {
        scoping,
        scope,
        declared: FxHashSet::default(),
    };
    statements
        .iter()
        .take_while(|statement| key.statement(statement))
        .count()
}
