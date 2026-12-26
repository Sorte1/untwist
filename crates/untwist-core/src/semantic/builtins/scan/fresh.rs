use oxc_ast::ast::*;
use oxc_ast_visit::{walk_js, VisitJs};
use oxc_semantic::Scoping;
use oxc_syntax::operator::AssignmentOperator;
use oxc_syntax::scope::ScopeFlags;
use oxc_syntax::symbol::{SymbolFlags, SymbolId};
use rustc_hash::{FxHashMap, FxHashSet};

use super::keys::write_count;

pub(super) fn fresh_symbols(
    program: &Program<'_>,
    scoping: &Scoping,
    local_top: bool,
) -> FxHashSet<SymbolId> {
    let mut found = Fresh {
        scoping,
        local_top,
        bound: FxHashMap::default(),
        plain: FxHashMap::default(),
        assigned: FxHashMap::default(),
        spoiled: FxHashSet::default(),
    };
    found.visit_program(program);
    let Fresh {
        bound,
        plain,
        assigned,
        spoiled,
        ..
    } = found;
    plain
        .iter()
        .filter(|(symbol, count)| {
            !spoiled.contains(symbol)
                && bound.get(symbol) == Some(count)
                && assigned.get(symbol).copied().unwrap_or(0) == write_count(scoping, **symbol)
        })
        .map(|(symbol, _)| *symbol)
        .collect()
}

struct Fresh<'s> {
    scoping: &'s Scoping,
    local_top: bool,
    bound: FxHashMap<SymbolId, usize>,
    plain: FxHashMap<SymbolId, usize>,
    assigned: FxHashMap<SymbolId, usize>,
    spoiled: FxHashSet<SymbolId>,
}

pub(super) fn is_fresh(expression: &Expression<'_>) -> bool {
    matches!(
        expression.without_parentheses(),
        Expression::ObjectExpression(_)
            | Expression::ArrayExpression(_)
            | Expression::FunctionExpression(_)
            | Expression::ArrowFunctionExpression(_)
            | Expression::ClassExpression(_)
    )
}

impl Fresh<'_> {
    fn accept(&mut self, id: Option<&BindingIdentifier<'_>>) {
        if let Some(symbol) = id.and_then(|id| id.symbol_id.get()) {
            *self.plain.entry(symbol).or_default() += 1;
        }
    }

    fn starts_empty(&self, id: &BindingIdentifier<'_>) -> bool {
        id.symbol_id.get().is_some_and(|symbol| {
            let at_root = self.scoping.symbol_scope_id(symbol) == self.scoping.root_scope_id();
            let var = !self
                .scoping
                .symbol_flags(symbol)
                .intersects(SymbolFlags::BlockScoped);
            self.local_top || !at_root || !var
        })
    }

    fn spoil_loop(&mut self, left: &ForStatementLeft<'_>) {
        if let ForStatementLeft::VariableDeclaration(declaration) = left {
            let bound = declaration
                .declarations
                .iter()
                .flat_map(|declarator| declarator.id.get_binding_identifiers());
            self.spoiled
                .extend(bound.filter_map(|id| id.symbol_id.get()));
        }
    }
}

impl<'a> VisitJs<'a> for Fresh<'_> {
    fn visit_binding_identifier(&mut self, it: &BindingIdentifier<'a>) {
        if let Some(symbol) = it.symbol_id.get() {
            *self.bound.entry(symbol).or_default() += 1;
        }
    }

    fn visit_variable_declarator(&mut self, it: &VariableDeclarator<'a>) {
        if let BindingPattern::BindingIdentifier(id) = &it.id {
            let plain = match &it.init {
                Some(init) => is_fresh(init),
                None => self.starts_empty(id),
            };
            if plain {
                self.accept(Some(id));
            }
        }
        walk_js::walk_variable_declarator(self, it);
    }

    fn visit_function(&mut self, it: &Function<'a>, flags: ScopeFlags) {
        self.accept(it.id.as_ref());
        walk_js::walk_function(self, it, flags);
    }

    fn visit_class(&mut self, it: &Class<'a>) {
        self.accept(it.id.as_ref());
        walk_js::walk_class(self, it);
    }

    fn visit_for_in_statement(&mut self, it: &ForInStatement<'a>) {
        self.spoil_loop(&it.left);
        walk_js::walk_for_in_statement(self, it);
    }

    fn visit_for_of_statement(&mut self, it: &ForOfStatement<'a>) {
        self.spoil_loop(&it.left);
        walk_js::walk_for_of_statement(self, it);
    }

    fn visit_assignment_expression(&mut self, it: &AssignmentExpression<'a>) {
        if let AssignmentTarget::AssignmentTargetIdentifier(id) = &it.left {
            let symbol = id
                .reference_id
                .get()
                .and_then(|reference| self.scoping.get_reference(reference).symbol_id());
            if let (AssignmentOperator::Assign, true, Some(symbol)) =
                (it.operator, is_fresh(&it.right), symbol)
            {
                *self.assigned.entry(symbol).or_default() += 1;
            }
        }
        walk_js::walk_assignment_expression(self, it);
    }
}
