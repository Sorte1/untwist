use oxc_ast::ast::{
    BindingPattern, ComputedMemberExpression, Expression, IdentifierReference, Program,
    VariableDeclarator, WithStatement,
};
use oxc_ast_visit::{walk, Visit};
use oxc_semantic::Scoping;
use oxc_syntax::symbol::SymbolId;
use std::collections::HashSet;
use untwist_core::ast_util::global::is_declared_reference;
use untwist_core::semantic::builtins::const_global_aliases;

use super::global_writes::GLOBAL_OBJECTS;

struct UnknownKeys<'s> {
    scoping: &'s Scoping,
    aliases: HashSet<SymbolId>,
    found: bool,
}

pub(super) fn reads_unknown_globals(program: &Program<'_>, scoping: &Scoping) -> bool {
    let mut keys = UnknownKeys {
        scoping,
        aliases: const_global_aliases(program, scoping).into_iter().collect(),
        found: false,
    };
    keys.visit_program(program);
    keys.found
}

fn is_static(key: &Expression<'_>) -> bool {
    matches!(
        key.without_parentheses(),
        Expression::StringLiteral(_) | Expression::NumericLiteral(_)
    )
}

impl UnknownKeys<'_> {
    fn is_alias(&self, id: &IdentifierReference<'_>) -> bool {
        id.reference_id
            .get()
            .and_then(|reference| self.scoping.get_reference(reference).symbol_id())
            .is_some_and(|symbol| self.aliases.contains(&symbol))
    }

    fn may_be_global(&self, object: &Expression<'_>) -> bool {
        match object.without_parentheses() {
            Expression::ThisExpression(_) => true,
            Expression::Identifier(id) => {
                self.is_alias(id)
                    || (GLOBAL_OBJECTS.contains(&id.name.as_str())
                        && !is_declared_reference(self.scoping, id))
            }
            Expression::StaticMemberExpression(member) => {
                GLOBAL_OBJECTS.contains(&member.property.name.as_str())
                    && self.may_be_global(&member.object)
            }
            Expression::ComputedMemberExpression(member) => self.may_be_global(&member.object),
            Expression::SequenceExpression(sequence) => sequence
                .expressions
                .last()
                .is_some_and(|last| self.may_be_global(last)),
            Expression::LogicalExpression(logical) => {
                self.may_be_global(&logical.left) || self.may_be_global(&logical.right)
            }
            Expression::ConditionalExpression(choice) => {
                self.may_be_global(&choice.consequent) || self.may_be_global(&choice.alternate)
            }
            _ => false,
        }
    }
}

impl<'a> Visit<'a> for UnknownKeys<'_> {
    fn visit_computed_member_expression(&mut self, it: &ComputedMemberExpression<'a>) {
        self.found |= !is_static(&it.expression) && self.may_be_global(&it.object);
        walk::walk_computed_member_expression(self, it);
    }

    fn visit_variable_declarator(&mut self, it: &VariableDeclarator<'a>) {
        let taken_apart = !matches!(it.id, BindingPattern::BindingIdentifier(_));
        self.found |= taken_apart
            && it
                .init
                .as_ref()
                .is_some_and(|init| self.may_be_global(init));
        walk::walk_variable_declarator(self, it);
    }

    fn visit_with_statement(&mut self, it: &WithStatement<'a>) {
        self.found = true;
        walk::walk_with_statement(self, it);
    }
}
