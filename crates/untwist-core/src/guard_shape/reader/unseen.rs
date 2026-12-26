use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_syntax::operator::AssignmentOperator;
use oxc_syntax::reference::ReferenceId;
use oxc_syntax::scope::ScopeFlags;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};

use super::super::controller::is_falsy_constant;
use super::bound::EVAL;
use crate::ast_util::key_names::{key_names, literal_text, text_names};
use crate::visit_js::{walk_js, VisitJs};

const GLOBAL_OBJECTS: [&str; 7] = [
    "globalThis",
    "window",
    "self",
    "global",
    "top",
    "parent",
    "frames",
];

pub(super) struct Unseen {
    switched_off: FxHashSet<ReferenceId>,
    declared_values: FxHashMap<SymbolId, usize>,
    names: FxHashSet<String>,
    writes_any_global: bool,
    runs_text: bool,
}

impl Unseen {
    pub(super) fn of(program: &Program<'_>, scoping: &Scoping) -> Self {
        let mut writes = Writes::default();
        writes.visit_program(program);
        let mut names = key_names(program, scoping);
        names.extend(text_names(program, scoping));
        let runs_text = names.contains(EVAL)
            || scoping.root_unresolved_references().contains_key(EVAL)
            || scoping.symbol_names().any(|name| name == EVAL);
        Unseen {
            switched_off: writes.switched_off,
            declared_values: writes.declared_values,
            names,
            writes_any_global: writes.any_global,
            runs_text,
        }
    }

    pub(super) fn spells(&self, name: &str) -> bool {
        self.names.contains(name)
    }

    pub(super) fn switches_off(&self, reference: ReferenceId) -> bool {
        self.switched_off.contains(&reference)
    }

    pub(super) fn declared_values(&self, symbol: SymbolId) -> usize {
        self.declared_values.get(&symbol).copied().unwrap_or(0)
    }

    pub(super) fn may_write(&self, name: &str) -> bool {
        self.runs_text || self.writes_any_global || self.spells(name)
    }
}

#[derive(Default)]
struct Writes {
    switched_off: FxHashSet<ReferenceId>,
    declared_values: FxHashMap<SymbolId, usize>,
    any_global: bool,
    functions: u32,
}

impl Writes {
    fn is_global_object(&self, object: &Expression<'_>) -> bool {
        match object.without_parentheses() {
            Expression::Identifier(id) => GLOBAL_OBJECTS.contains(&id.name.as_str()),
            Expression::ThisExpression(_) => self.functions == 0,
            _ => false,
        }
    }
}

impl<'a> VisitJs<'a> for Writes {
    crate::hooks!(
        visit_assignment_expression,
        visit_simple_assignment_target,
        visit_variable_declarator,
        visit_for_statement_left,
        visit_binding_identifier,
        visit_function
    );

    fn visit_variable_declarator(&mut self, it: &VariableDeclarator<'a>) {
        if it.init.is_some() {
            walk_js::walk_variable_declarator(self, it);
        }
    }

    fn visit_for_statement_left(&mut self, it: &ForStatementLeft<'a>) {
        match it {
            ForStatementLeft::VariableDeclaration(declaration) => {
                for declarator in &declaration.declarations {
                    walk_js::walk_variable_declarator(self, declarator);
                }
            }
            _ => walk_js::walk_for_statement_left(self, it),
        }
    }

    fn visit_binding_identifier(&mut self, it: &BindingIdentifier<'a>) {
        if let Some(symbol) = it.symbol_id.get() {
            *self.declared_values.entry(symbol).or_default() += 1;
        }
    }

    fn visit_assignment_expression(&mut self, it: &AssignmentExpression<'a>) {
        if it.operator == AssignmentOperator::Assign && is_falsy_constant(&it.right) {
            if let AssignmentTarget::AssignmentTargetIdentifier(id) = &it.left {
                self.switched_off.extend(id.reference_id.get());
            }
        }
        walk_js::walk_assignment_expression(self, it);
    }

    fn visit_simple_assignment_target(&mut self, it: &SimpleAssignmentTarget<'a>) {
        if let SimpleAssignmentTarget::ComputedMemberExpression(member) = it {
            self.any_global |= self.is_global_object(&member.object)
                && literal_text(&member.expression).is_none()
                && !matches!(member.expression, Expression::NumericLiteral(_));
        }
        walk_js::walk_simple_assignment_target(self, it);
    }

    fn visit_function(&mut self, it: &Function<'a>, flags: ScopeFlags) {
        self.functions += 1;
        walk_js::walk_function(self, it, flags);
        self.functions -= 1;
    }
}

pub(super) fn is_plain_data(value: &Expression<'_>) -> bool {
    match value.without_parentheses() {
        Expression::ObjectExpression(object) => object.properties.iter().all(is_plain_property),
        Expression::ArrayExpression(array) => array.elements.iter().all(|element| {
            element.is_elision() || element.as_expression().is_some_and(is_plain_data)
        }),
        literal => literal.is_literal(),
    }
}

fn is_plain_property(property: &ObjectPropertyKind<'_>) -> bool {
    matches!(property, ObjectPropertyKind::ObjectProperty(property)
        if !property.computed && is_plain_data(&property.value))
}
