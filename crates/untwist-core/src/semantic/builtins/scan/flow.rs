use oxc_ast::ast::*;
use oxc_ast_visit::{walk_js, VisitJs};
use oxc_syntax::symbol::SymbolId;

use super::fresh::fresh_symbols;
use super::reach::{key_of, Key};
use super::windows::{is_route, property_route};
use super::{Scan, GLOBAL_OBJECTS};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WindowFlow {
    pub escapes: bool,
    pub leaves_by_a_pattern: bool,
    pub written: bool,
    pub written_names: Vec<String>,
    pub defined_names: Vec<String>,
    pub kept: Vec<String>,
    pub stores: Vec<String>,
    pub reads_unknown_keys: bool,
}

impl Scan<'_> {
    pub(super) fn is_shared_by_scripts(&self, symbol: SymbolId) -> bool {
        !self.local_top && self.scoping.symbol_scope_id(symbol) == self.scoping.root_scope_id()
    }

    pub(super) fn keeps_window(&self, symbol: Option<SymbolId>) -> bool {
        self.flow && symbol.is_some_and(|symbol| self.is_shared_by_scripts(symbol))
    }

    pub(super) fn window_flow(&self) -> WindowFlow {
        let symbols = self.store_writes.borrow();
        let fresh = match symbols.is_empty() {
            true => Default::default(),
            false => fresh_symbols(self.program, self.scoping, self.local_top),
        };
        let swapped = |symbol: &SymbolId| {
            let shared = self.is_shared_by_scripts(*symbol);
            !fresh.contains(symbol) || (shared && names_a_window(self.scoping.symbol_name(*symbol)))
        };
        let mut uses = WindowUses {
            scan: self,
            unknown_keys: false,
            handed_on: false,
        };
        uses.visit_program(self.program);
        WindowFlow {
            escapes: self.window_escaped || self.deferred_escape(),
            leaves_by_a_pattern: uses.handed_on,
            written: self.any_name_written.get() || symbols.iter().any(swapped),
            written_names: self.names_written.borrow().iter().cloned().collect(),
            defined_names: self.names_defined.iter().cloned().collect(),
            kept: self.names_of(self.shared_symbols().filter(|id| self.window_local(*id))),
            stores: self.names_of(
                symbols
                    .iter()
                    .copied()
                    .filter(|symbol| self.is_shared_by_scripts(*symbol)),
            ),
            reads_unknown_keys: uses.unknown_keys,
        }
    }

    fn shared_symbols(&self) -> impl Iterator<Item = SymbolId> + '_ {
        self.scoping
            .get_bindings(self.scoping.root_scope_id())
            .values()
            .copied()
            .filter(|symbol| self.is_shared_by_scripts(*symbol))
    }

    fn names_of(&self, symbols: impl Iterator<Item = SymbolId>) -> Vec<String> {
        symbols
            .map(|symbol| self.scoping.symbol_name(symbol).to_string())
            .collect()
    }

    fn unknown_key(&self, key: Key<'_>) -> bool {
        matches!(self.sharpen(key), Key::Unknown(key) if self.known_key(key).is_none())
    }

    fn takes_unknown_key(&self, computed: bool, key: &PropertyKey<'_>) -> bool {
        computed
            && key
                .as_expression()
                .is_some_and(|key| self.unknown_key(key_of(key)))
    }

    fn opens_binding(&self, pattern: &BindingPattern<'_>) -> bool {
        match pattern {
            BindingPattern::ObjectPattern(object) => {
                object.rest.is_some()
                    || object
                        .properties
                        .iter()
                        .any(|property| self.takes_unknown_key(property.computed, &property.key))
            }
            BindingPattern::AssignmentPattern(assignment) => self.opens_binding(&assignment.left),
            _ => false,
        }
    }

    fn is_unresolved(&self, id: &IdentifierReference<'_>) -> bool {
        id.reference_id
            .get()
            .and_then(|reference| self.scoping.get_reference(reference).symbol_id())
            .is_none()
    }

    fn is_untracked(&self, target: &AssignmentTarget<'_>) -> bool {
        match target {
            AssignmentTarget::AssignmentTargetIdentifier(id) => self.is_unresolved(id),
            other => other.as_assignment_target_pattern().is_none(),
        }
    }

    fn opens_target(&self, target: &AssignmentTarget<'_>) -> bool {
        let AssignmentTarget::ObjectAssignmentTarget(object) = target else {
            return false;
        };
        object.rest.is_some()
            || object.properties.iter().any(|property| match property {
                AssignmentTargetProperty::AssignmentTargetPropertyProperty(property) => {
                    self.takes_unknown_key(property.computed, &property.name)
                }
                AssignmentTargetProperty::AssignmentTargetPropertyIdentifier(_) => false,
            })
    }
}

fn names_a_window(name: &str) -> bool {
    is_route(name) || GLOBAL_OBJECTS.contains(&name)
}

struct WindowUses<'s, 'p> {
    scan: &'s Scan<'p>,
    unknown_keys: bool,
    handed_on: bool,
}

impl<'a> VisitJs<'a> for WindowUses<'_, '_> {
    fn visit_computed_member_expression(&mut self, it: &ComputedMemberExpression<'a>) {
        self.unknown_keys |=
            self.scan.unknown_key(key_of(&it.expression)) && self.scan.may_be_window(&it.object);
        walk_js::walk_computed_member_expression(self, it);
    }

    fn visit_variable_declarator(&mut self, it: &VariableDeclarator<'a>) {
        self.unknown_keys |= self.scan.opens_binding(&it.id)
            && it
                .init
                .as_ref()
                .is_some_and(|init| self.scan.may_be_window(init));
        walk_js::walk_variable_declarator(self, it);
    }

    fn visit_assignment_expression(&mut self, it: &AssignmentExpression<'a>) {
        self.unknown_keys |= self.scan.opens_target(&it.left) && self.scan.may_be_window(&it.right);
        walk_js::walk_assignment_expression(self, it);
    }

    fn visit_binding_property(&mut self, it: &BindingProperty<'a>) {
        self.unknown_keys |= property_route(&it.key) && self.scan.opens_binding(&it.value);
        walk_js::walk_binding_property(self, it);
    }

    fn visit_assignment_target_property_property(
        &mut self,
        it: &AssignmentTargetPropertyProperty<'a>,
    ) {
        let target = match &it.binding {
            AssignmentTargetMaybeDefault::AssignmentTargetWithDefault(with) => Some(&with.binding),
            other => other.as_assignment_target(),
        };
        if let Some(target) = target.filter(|_| property_route(&it.name)) {
            self.unknown_keys |= self.scan.opens_target(target);
            self.handed_on |= self.scan.is_untracked(target);
        }
        walk_js::walk_assignment_target_property_property(self, it);
    }

    fn visit_assignment_target_property_identifier(
        &mut self,
        it: &AssignmentTargetPropertyIdentifier<'a>,
    ) {
        self.handed_on |=
            is_route(it.binding.name.as_str()) && self.scan.is_unresolved(&it.binding);
        walk_js::walk_assignment_target_property_identifier(self, it);
    }
}
