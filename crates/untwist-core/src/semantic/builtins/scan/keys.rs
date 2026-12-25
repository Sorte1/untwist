use oxc_ast::ast::*;
use oxc_ast_visit::{walk_js, VisitJs};
use oxc_semantic::Scoping;
use oxc_syntax::operator::{AssignmentOperator, BinaryOperator};
use oxc_syntax::symbol::{SymbolFlags, SymbolId};
use rustc_hash::{FxHashMap, FxHashSet};

use super::definers::{exact_definer, symbol_of, DefinerHolders, ExactDefiners, FoundDefiners};
use super::numeric::ARGUMENTS;
use super::windows::calls_a_path;
use crate::semantic::{block_function_symbols, AnnexBWrites};

const EXACT_INTEGER: f64 = 9_007_199_254_740_991.0;

pub(super) type ConstKeys = FxHashMap<SymbolId, String>;

pub(super) type SymbolKeys = FxHashSet<SymbolId>;

const SYMBOL: &str = "Symbol";

const GLOBAL_THIS: &str = "globalThis";

pub(super) fn literal_text(expression: &Expression<'_>) -> Option<String> {
    match expression.without_parentheses() {
        Expression::StringLiteral(literal) => literal.value.as_str().map(str::to_string),
        Expression::TemplateLiteral(template) if template.expressions.is_empty() => template
            .quasis
            .first()
            .and_then(|quasi| quasi.value.cooked.as_ref())
            .and_then(|cooked| cooked.as_str())
            .map(str::to_string),
        Expression::NumericLiteral(literal) => number_text(literal.value),
        Expression::BinaryExpression(binary) if binary.operator == BinaryOperator::Addition => {
            let left = literal_text(&binary.left)?;
            let right = literal_text(&binary.right)?;
            let numbers = is_number(&binary.left) && is_number(&binary.right);
            (!numbers).then(|| left + &right)
        }
        _ => None,
    }
}

pub(super) fn key_text(
    key: &Expression<'_>,
    scoping: &Scoping,
    consts: &ConstKeys,
) -> Option<String> {
    literal_text(key).or_else(|| match key.without_parentheses() {
        Expression::Identifier(id) => consts.get(&symbol_of(scoping, id)?).cloned(),
        _ => None,
    })
}

fn is_number(expression: &Expression<'_>) -> bool {
    matches!(
        expression.without_parentheses(),
        Expression::NumericLiteral(_)
    )
}

fn number_text(value: f64) -> Option<String> {
    let exact = value.fract() == 0.0 && value.abs() <= EXACT_INTEGER;
    match exact {
        true if value == 0.0 => Some("0".to_string()),
        true => Some(format!("{}", value as i64)),
        false => None,
    }
}

pub(super) struct Constants {
    pub(super) keys: ConstKeys,
    pub(super) definers: DefinerHolders,
    pub(super) exact: ExactDefiners,
    pub(super) calls_a_path: bool,
}

pub(super) fn constants(program: &Program<'_>, scoping: &oxc_semantic::Scoping) -> Constants {
    let mut found = Consts {
        scoping,
        keys: FxHashMap::default(),
        definers: FoundDefiners::default(),
        calls_a_path: false,
    };
    found.visit_program(program);
    let (definers, exact) = found.definers.close();
    Constants {
        keys: found.keys,
        definers,
        exact,
        calls_a_path: found.calls_a_path,
    }
}

struct Consts<'s> {
    scoping: &'s oxc_semantic::Scoping,
    keys: ConstKeys,
    definers: FoundDefiners,
    calls_a_path: bool,
}

impl<'a> VisitJs<'a> for Consts<'_> {
    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        self.calls_a_path = self.calls_a_path || calls_a_path(it);
        walk_js::walk_call_expression(self, it);
    }

    fn visit_variable_declarator(&mut self, it: &VariableDeclarator<'a>) {
        if let (BindingPattern::BindingIdentifier(id), Some(init)) = (&it.id, &it.init) {
            if let Some(symbol) = id.symbol_id.get() {
                let constant = self
                    .scoping
                    .symbol_flags(symbol)
                    .contains(SymbolFlags::ConstVariable);
                if let Some(text) = constant.then(|| literal_text(init)).flatten() {
                    self.keys.insert(symbol, text);
                }
                if constant {
                    let method = exact_definer(init, self.scoping, &ExactDefiners::default());
                    self.definers
                        .exact
                        .extend(method.map(|method| (symbol, method)));
                }
                self.definers.hold(symbol, init, self.scoping);
            }
        }
        walk_js::walk_variable_declarator(self, it);
    }

    fn visit_assignment_expression(&mut self, it: &AssignmentExpression<'a>) {
        if let AssignmentTarget::AssignmentTargetIdentifier(id) = &it.left {
            if let Some(symbol) = symbol_of(self.scoping, id) {
                self.definers.hold(symbol, &it.right, self.scoping);
            }
        }
        walk_js::walk_assignment_expression(self, it);
    }
}

pub(super) fn symbol_keys(
    program: &Program<'_>,
    scoping: &oxc_semantic::Scoping,
    module: bool,
    key_text: &dyn Fn(&Expression<'_>) -> Option<String>,
) -> SymbolKeys {
    let unresolved = scoping.root_unresolved_references();
    if !unresolved.contains_key(SYMBOL) && !unresolved.contains_key(GLOBAL_THIS) {
        return SymbolKeys::default();
    }
    if !symbol_is_kept(program, scoping) {
        return SymbolKeys::default();
    }
    let mut found = Symbols {
        scoping,
        key_text,
        declared: FxHashSet::default(),
        assigned: FxHashMap::default(),
        spoiled: FxHashSet::default(),
        bindings: FxHashMap::default(),
        declarators: FxHashMap::default(),
    };
    found.visit_program(program);
    let Symbols {
        declared,
        assigned,
        spoiled,
        bindings,
        declarators,
        ..
    } = found;
    let candidates: SymbolKeys = declared
        .into_iter()
        .filter(|symbol| {
            !spoiled.contains(symbol)
                && bindings.get(symbol) == declarators.get(symbol)
                && scoping.symbol_name(*symbol) != ARGUMENTS
                && plain_binding(scoping, *symbol, module)
                && assigned.get(symbol).copied().unwrap_or(0) == write_count(scoping, *symbol)
        })
        .collect();
    let names = candidates
        .iter()
        .map(|symbol| scoping.symbol_name(*symbol))
        .collect();
    if !block_function_named(scoping, &names) {
        return candidates;
    }
    let annex_b = AnnexBWrites::of(program, scoping);
    candidates
        .into_iter()
        .filter(|symbol| !annex_b.may_write(*symbol))
        .collect()
}

pub(super) fn symbol_is_kept(program: &Program<'_>, scoping: &oxc_semantic::Scoping) -> bool {
    if crate::semantic::every_global_foreign() || crate::semantic::is_foreign_global(SYMBOL) {
        return false;
    }
    let written = scoping
        .root_unresolved_references()
        .iter()
        .filter(|(name, _)| name.as_str() == SYMBOL)
        .flat_map(|(_, references)| references)
        .any(|reference| scoping.get_reference(*reference).is_write());
    !written && !redeclares_symbol(program, scoping)
}

fn block_function_named(scoping: &oxc_semantic::Scoping, names: &FxHashSet<&str>) -> bool {
    !names.is_empty()
        && block_function_symbols(scoping)
            .iter()
            .any(|symbol| names.contains(scoping.symbol_name(*symbol)))
}

fn redeclares_symbol(program: &Program<'_>, scoping: &oxc_semantic::Scoping) -> bool {
    block_function_named(scoping, &FxHashSet::from_iter([SYMBOL]))
        && AnnexBWrites::of(program, scoping)
            .functions()
            .iter()
            .any(|function| scoping.symbol_name(function.function) == SYMBOL)
}

const PLAIN_BINDING: SymbolFlags = SymbolFlags::FunctionScopedVariable
    .union(SymbolFlags::BlockScopedVariable)
    .union(SymbolFlags::ConstVariable);

fn plain_binding(scoping: &oxc_semantic::Scoping, symbol: SymbolId, module: bool) -> bool {
    let flags = scoping.symbol_flags(symbol);
    if !PLAIN_BINDING.contains(flags) {
        return false;
    }
    if module || scoping.symbol_scope_id(symbol) != scoping.root_scope_id() {
        return true;
    }
    !flags.contains(SymbolFlags::FunctionScopedVariable)
        && !crate::semantic::every_global_foreign()
        && !crate::semantic::is_foreign_global(scoping.symbol_name(symbol))
}

pub(super) fn write_count(scoping: &oxc_semantic::Scoping, symbol: SymbolId) -> usize {
    scoping
        .get_resolved_references(symbol)
        .filter(|reference| reference.is_write())
        .count()
}

struct Symbols<'s> {
    scoping: &'s oxc_semantic::Scoping,
    key_text: &'s dyn Fn(&Expression<'_>) -> Option<String>,
    declared: SymbolKeys,
    assigned: FxHashMap<SymbolId, usize>,
    spoiled: SymbolKeys,
    bindings: FxHashMap<SymbolId, usize>,
    declarators: FxHashMap<SymbolId, usize>,
}

fn global_reference(scoping: &oxc_semantic::Scoping, id: &IdentifierReference<'_>) -> bool {
    id.reference_id
        .get()
        .is_some_and(|reference| scoping.get_reference(reference).symbol_id().is_none())
}

fn last_of<'k, 'a>(expression: &'k Expression<'a>) -> Option<&'k Expression<'a>> {
    match expression.without_parentheses() {
        Expression::SequenceExpression(sequence) => sequence.expressions.last().and_then(last_of),
        other => Some(other),
    }
}

impl Symbols<'_> {
    fn names_symbol(&self, callee: &Expression<'_>) -> bool {
        match last_of(callee) {
            Some(Expression::Identifier(id)) => {
                id.name == SYMBOL && global_reference(self.scoping, id)
            }
            Some(Expression::StaticMemberExpression(member)) => {
                member.property.name == SYMBOL && self.is_global_object(&member.object)
            }
            Some(Expression::ComputedMemberExpression(member)) => {
                (self.key_text)(&member.expression).is_some_and(|key| key == SYMBOL)
                    && self.is_global_object(&member.object)
            }
            _ => false,
        }
    }

    fn is_global_object(&self, object: &Expression<'_>) -> bool {
        matches!(object.without_parentheses(), Expression::Identifier(id)
            if id.name == GLOBAL_THIS && global_reference(self.scoping, id))
    }

    fn makes_a_fresh_symbol(&self, init: &Expression<'_>) -> bool {
        let Expression::CallExpression(call) = init.without_parentheses() else {
            return false;
        };
        let described = match call.arguments.as_slice() {
            [] => true,
            [only] => only.as_expression().and_then(literal_text).is_some(),
            _ => false,
        };
        self.names_symbol(&call.callee) && !call.optional && described
    }

    fn record(&mut self, symbol: Option<SymbolId>, fresh: bool) {
        let Some(symbol) = symbol else {
            return;
        };
        match fresh {
            true => self.declared.insert(symbol),
            false => self.spoiled.insert(symbol),
        };
    }
}

impl<'a> VisitJs<'a> for Symbols<'_> {
    fn visit_binding_identifier(&mut self, it: &BindingIdentifier<'a>) {
        if let Some(symbol) = it.symbol_id.get() {
            *self.bindings.entry(symbol).or_default() += 1;
        }
    }

    fn visit_variable_declarator(&mut self, it: &VariableDeclarator<'a>) {
        if let BindingPattern::BindingIdentifier(id) = &it.id {
            if let Some(symbol) = id.symbol_id.get() {
                *self.declarators.entry(symbol).or_default() += 1;
            }
            let fresh = it
                .init
                .as_ref()
                .is_none_or(|init| self.makes_a_fresh_symbol(init));
            self.record(id.symbol_id.get(), fresh);
        }
        walk_js::walk_variable_declarator(self, it);
    }

    fn visit_assignment_expression(&mut self, it: &AssignmentExpression<'a>) {
        if let AssignmentTarget::AssignmentTargetIdentifier(id) = &it.left {
            let symbol = id
                .reference_id
                .get()
                .and_then(|reference| self.scoping.get_reference(reference).symbol_id());
            if let Some(symbol) = symbol {
                if it.operator == AssignmentOperator::Assign && self.makes_a_fresh_symbol(&it.right)
                {
                    *self.assigned.entry(symbol).or_default() += 1;
                }
            }
        }
        walk_js::walk_assignment_expression(self, it);
    }

    fn visit_for_in_statement(&mut self, it: &ForInStatement<'a>) {
        self.spoil_head(&it.left);
        walk_js::walk_for_in_statement(self, it);
    }

    fn visit_for_of_statement(&mut self, it: &ForOfStatement<'a>) {
        self.spoil_head(&it.left);
        walk_js::walk_for_of_statement(self, it);
    }
}

impl Symbols<'_> {
    fn spoil_head(&mut self, head: &ForStatementLeft<'_>) {
        let ForStatementLeft::VariableDeclaration(declaration) = head else {
            return;
        };
        for declarator in &declaration.declarations {
            for id in declarator.id.get_binding_identifiers() {
                if let Some(symbol) = id.symbol_id.get() {
                    self.spoiled.insert(symbol);
                }
            }
        }
    }
}
