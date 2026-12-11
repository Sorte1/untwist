use oxc_ast::ast::*;
use oxc_ast_visit::{walk, Visit};
use oxc_semantic::Scoping;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::FxHashSet;

use crate::bindings::resolved_symbol;

pub(crate) fn makers(
    program: &Program<'_>,
    scoping: &Scoping,
    is_regexp: &dyn Fn(SymbolId) -> bool,
) -> FxHashSet<SymbolId> {
    let mut scan = Makers {
        scoping,
        is_regexp,
        found: FxHashSet::default(),
    };
    scan.visit_program(program);
    scan.found
}

struct Makers<'s> {
    scoping: &'s Scoping,
    is_regexp: &'s dyn Fn(SymbolId) -> bool,
    found: FxHashSet<SymbolId>,
}

fn simple_parameters(params: &FormalParameters<'_>) -> Option<Vec<SymbolId>> {
    if params.rest.is_some() {
        return None;
    }
    params
        .items
        .iter()
        .map(|param| match (&param.pattern, &param.initializer) {
            (BindingPattern::BindingIdentifier(id), None) => id.symbol_id.get(),
            _ => None,
        })
        .collect()
}

impl Makers<'_> {
    fn forwards(&self, init: &Expression<'_>) -> bool {
        let Expression::CallExpression(outer) = init.without_parentheses() else {
            return false;
        };
        let Expression::ArrowFunctionExpression(wrapper) = outer.callee.without_parentheses()
        else {
            return false;
        };
        let Some(Expression::ArrowFunctionExpression(maker)) = wrapper
            .get_expression()
            .map(Expression::without_parentheses)
        else {
            return false;
        };
        let Some(params) = simple_parameters(&maker.params) else {
            return false;
        };
        let Some(Expression::CallExpression(inner)) =
            maker.get_expression().map(Expression::without_parentheses)
        else {
            return false;
        };
        let Expression::Identifier(callee) = inner.callee.without_parentheses() else {
            return false;
        };
        let forwarded = inner.arguments.iter().all(|argument| {
            matches!(argument, Argument::Identifier(id)
                if resolved_symbol(id, self.scoping).is_some_and(|symbol| params.contains(&symbol)))
        });
        !inner.optional
            && forwarded
            && resolved_symbol(callee, self.scoping).is_some_and(|symbol| (self.is_regexp)(symbol))
    }
}

impl<'a> Visit<'a> for Makers<'_> {
    fn visit_variable_declaration(&mut self, it: &VariableDeclaration<'a>) {
        if it.kind == VariableDeclarationKind::Const {
            for declarator in &it.declarations {
                let BindingPattern::BindingIdentifier(id) = &declarator.id else {
                    continue;
                };
                let maker = declarator
                    .init
                    .as_ref()
                    .is_some_and(|init| self.forwards(init));
                if let (true, Some(symbol)) = (maker, id.symbol_id.get()) {
                    self.found.insert(symbol);
                }
            }
        }
        walk::walk_variable_declaration(self, it);
    }
}
