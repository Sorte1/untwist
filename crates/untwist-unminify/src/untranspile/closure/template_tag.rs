use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_syntax::reference::ReferenceId;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::FxHashSet;
use untwist_core::visit_js::{walk_js, VisitJs};

use super::chain::resolves_to;

struct Uses<'s> {
    scoping: &'s Scoping,
    strings: SymbolId,
    approved: FxHashSet<ReferenceId>,
    indexes: FxHashSet<SymbolId>,
    counters: FxHashSet<SymbolId>,
    not_counters: FxHashSet<SymbolId>,
    stepped: FxHashSet<ReferenceId>,
    bad: bool,
}

fn reference_of<'k, 'a>(expression: &'k Expression<'a>) -> Option<&'k IdentifierReference<'a>> {
    match expression {
        Expression::Identifier(id) => Some(id),
        _ => None,
    }
}

impl Uses<'_> {
    fn is_strings(&self, expression: &Expression<'_>) -> bool {
        reference_of(expression).is_some_and(|id| resolves_to(id, self.strings, self.scoping))
    }

    fn approve(&mut self, expression: &Expression<'_>) {
        if let Some(reference) = reference_of(expression).and_then(|id| id.reference_id.get()) {
            self.approved.insert(reference);
        }
    }

    fn base<'k, 'a>(&self, object: &'k Expression<'a>) -> Option<&'k Expression<'a>> {
        if self.is_strings(object) {
            return Some(object);
        }
        match object {
            Expression::StaticMemberExpression(raw)
                if !raw.optional
                    && raw.property.name.as_str() == "raw"
                    && self.is_strings(&raw.object) =>
            {
                Some(&raw.object)
            }
            _ => None,
        }
    }

    fn index_fits(&mut self, index: &Expression<'_>) -> bool {
        match index {
            Expression::NumericLiteral(_) => true,
            Expression::Identifier(id) => {
                let symbol = id
                    .reference_id
                    .get()
                    .and_then(|reference| self.scoping.get_reference(reference).symbol_id());
                let Some(symbol) = symbol else {
                    return false;
                };
                self.indexes.insert(symbol);
                true
            }
            _ => false,
        }
    }

    fn read(&mut self, expression: &Expression<'_>) {
        match expression {
            Expression::StaticMemberExpression(member)
                if !member.optional && member.property.name.as_str() == "length" =>
            {
                if let Some(base) = self.base(&member.object) {
                    self.approve(base);
                }
            }
            Expression::ComputedMemberExpression(member) if !member.optional => {
                let base = self.base(&member.object);
                if let Some(base) = base {
                    if self.index_fits(&member.expression) {
                        self.approve(base);
                    }
                }
            }
            _ => {}
        }
    }

    fn counters_fit(&self) -> bool {
        self.indexes.iter().all(|symbol| {
            self.counters.contains(symbol)
                && !self.not_counters.contains(symbol)
                && self.scoping.symbol_redeclarations(*symbol).is_empty()
                && self
                    .scoping
                    .get_resolved_reference_ids(*symbol)
                    .iter()
                    .filter(|reference| self.scoping.get_reference(**reference).is_write())
                    .all(|reference| self.stepped.contains(reference))
        })
    }
}

impl<'a> VisitJs<'a> for Uses<'_> {
    untwist_core::hooks!(
        visit_expression,
        visit_identifier_reference,
        visit_update_expression,
        visit_variable_declarator,
    );

    fn visit_expression(&mut self, it: &Expression<'a>) {
        self.read(it);
        walk_js::walk_expression(self, it);
    }

    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        if it.name.as_str() == "arguments" {
            self.bad = true;
            return;
        }
        let mine = resolves_to(it, self.strings, self.scoping);
        let approved = it
            .reference_id
            .get()
            .is_some_and(|reference| self.approved.contains(&reference));
        self.bad |= mine && !approved;
    }

    fn visit_update_expression(&mut self, it: &UpdateExpression<'a>) {
        if let SimpleAssignmentTarget::AssignmentTargetIdentifier(id) = &it.argument {
            if let Some(reference) = id.reference_id.get() {
                self.stepped.insert(reference);
            }
        }
        walk_js::walk_update_expression(self, it);
    }

    fn visit_variable_declarator(&mut self, it: &VariableDeclarator<'a>) {
        if let BindingPattern::BindingIdentifier(id) = &it.id {
            if let Some(symbol) = id.symbol_id.get() {
                let numeric = it
                    .init
                    .as_ref()
                    .is_none_or(|init| matches!(init, Expression::NumericLiteral(_)));
                if numeric {
                    self.counters.insert(symbol);
                } else {
                    self.not_counters.insert(symbol);
                }
            }
        }
        walk_js::walk_variable_declarator(self, it);
    }
}

fn constant(symbol: SymbolId, scoping: &Scoping) -> bool {
    scoping.symbol_redeclarations(symbol).is_empty()
        && !scoping
            .get_resolved_references(symbol)
            .any(|reference| reference.is_write())
}

fn reads_strings_only(function: &Function<'_>, scoping: &Scoping) -> bool {
    let Some(first) = function.params.items.first() else {
        return false;
    };
    let BindingPattern::BindingIdentifier(id) = &first.pattern else {
        return false;
    };
    let (Some(strings), Some(body)) = (id.symbol_id.get(), function.body.as_ref()) else {
        return false;
    };
    let mut uses = Uses {
        scoping,
        strings,
        approved: FxHashSet::default(),
        indexes: FxHashSet::default(),
        counters: FxHashSet::default(),
        not_counters: FxHashSet::default(),
        stepped: FxHashSet::default(),
        bad: false,
    };
    uses.visit_function_body(body);
    first.initializer.is_none() && constant(strings, scoping) && !uses.bad && uses.counters_fit()
}

pub fn plain_tags(program: &Program<'_>, scoping: &Scoping) -> FxHashSet<SymbolId> {
    program
        .body
        .iter()
        .filter_map(|statement| match statement {
            Statement::FunctionDeclaration(function) => Some(function),
            _ => None,
        })
        .filter_map(|function| {
            let symbol = function.id.as_ref()?.symbol_id.get()?;
            (constant(symbol, scoping) && reads_strings_only(function, scoping)).then_some(symbol)
        })
        .collect()
}
