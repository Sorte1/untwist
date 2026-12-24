use oxc_ast::ast::*;
use oxc_syntax::symbol::SymbolFlags;

use super::definers::{definer_named, each_value, exact_definer, owns_a_definer, symbol_of};
use super::fresh::is_fresh;
use super::held::{held_names, Facts, HeldNames, Names};
use super::reach::{member_of, Key};
use super::Scan;

pub(super) const ASSIGN: &str = "assign";

pub(super) const DEFINE_PROPERTIES: &str = "defineProperties";

const PROTOTYPE_KEYS: [&str; 3] = ["prototype", "constructor", "__proto__"];

fn is_literal_key(property: &ObjectPropertyKind<'_>) -> bool {
    let ObjectPropertyKind::ObjectProperty(property) = property else {
        return false;
    };
    property.kind == PropertyKind::Init
        && property.key.static_name().is_some_and(|name| {
            name.as_str()
                .is_some_and(|name| !PROTOTYPE_KEYS.contains(&name))
        })
}

pub(super) fn is_plain_literal(source: &Expression<'_>) -> bool {
    match source.without_parentheses() {
        Expression::ObjectExpression(object) => object.properties.iter().all(is_literal_key),
        _ => false,
    }
}

pub(super) fn has_literal_descriptors(source: &Expression<'_>) -> bool {
    let Expression::ObjectExpression(object) = source.without_parentheses() else {
        return false;
    };
    object.properties.iter().all(|property| {
        property
            .as_property()
            .is_some_and(|property| is_plain_literal(&property.value))
    })
}

fn may_be_a_prototype(target: &Expression<'_>) -> bool {
    match member_of(target) {
        Some((_, Key::Name(name))) => PROTOTYPE_KEYS.contains(&name),
        Some((_, Key::Unknown(_))) => true,
        _ => false,
    }
}

fn whole_argument<'e, 'a>(argument: &'e Argument<'a>) -> Option<&'e Expression<'a>> {
    match argument {
        Argument::SpreadElement(spread) => Some(&spread.argument),
        other => other.as_expression(),
    }
}

impl Scan<'_> {
    fn facts(&self) -> Facts<'_> {
        let constants = self.constants();
        Facts {
            scoping: self.scoping,
            consts: &constants.keys,
            exact: &constants.exact,
        }
    }

    fn held(&self) -> &HeldNames {
        self.held.get_or_init(|| {
            self.record("held");
            held_names(self.program, self.facts())
        })
    }

    fn source_names(&self, source: &Expression<'_>) -> Vec<String> {
        let names = Names::of(source, self.facts());
        match names.has_links() {
            true => names.follow(self.held()),
            false => names.known(),
        }
    }

    fn is_unchanged_literal(&self, source: &Expression<'_>, method: &str) -> bool {
        let Expression::Identifier(id) = source.without_parentheses() else {
            return false;
        };
        symbol_of(self.scoping, id)
            .filter(|symbol| !self.is_reachable_by_scripts(*symbol))
            .is_some_and(|symbol| {
                self.held()
                    .is_unchanged_literal(symbol, method, self.scoping)
            })
    }

    pub(super) fn exact_definer(&self, callee: &Expression<'_>) -> Option<&'static str> {
        exact_definer(callee, self.scoping, &self.constants().exact)
    }

    pub(super) fn called_definers(&self, call: &CallExpression<'_>) -> Vec<&'static str> {
        let may_write = match call.arguments.as_slice() {
            [] => false,
            [Argument::SpreadElement(_)] => true,
            [_] => false,
            [target, ..] => !target.as_expression().is_some_and(is_fresh),
        };
        match may_write && !self.calls_a_declared_function(&call.callee) {
            true => self.definers(&call.callee),
            false => Vec::new(),
        }
    }

    fn calls_a_declared_function(&self, callee: &Expression<'_>) -> bool {
        let Expression::Identifier(id) = callee.without_parentheses() else {
            return false;
        };
        symbol_of(self.scoping, id).is_some_and(|symbol| {
            self.scoping.symbol_flags(symbol) == SymbolFlags::Function
                && !self.scoping.symbol_is_mutated(symbol)
        })
    }

    fn writes_only_its_names(&self, call: &CallExpression<'_>) -> bool {
        let direct = definer_named(&call.callee).filter(|_| self.is_definer(&call.callee));
        let Some(method) = direct.or_else(|| self.exact_definer(&call.callee)) else {
            return false;
        };
        let mut parts = call.arguments.iter().map(Argument::as_expression);
        let target = parts.next().flatten();
        target.is_some_and(|target| !may_be_a_prototype(target))
            && parts.all(|source| {
                source.is_some_and(|source| {
                    self.is_unchanged_literal(source, method)
                        || is_plain_literal(source)
                            && (method == ASSIGN || has_literal_descriptors(source))
                })
            })
    }

    pub(super) fn definers(&self, callee: &Expression<'_>) -> Vec<&'static str> {
        let mut definers = Vec::new();
        each_value(callee, &mut |value| {
            if let Expression::Identifier(id) = value {
                let held = symbol_of(self.scoping, id)
                    .and_then(|symbol| self.constants().definers.get(&symbol));
                definers.extend(held.into_iter().flatten());
            } else {
                definers.extend(definer_named(value));
            }
        });
        definers
    }

    pub(super) fn judge_named_definitions(
        &mut self,
        call: &CallExpression<'_>,
        definers: &[&'static str],
    ) {
        let copies = [ASSIGN, DEFINE_PROPERTIES]
            .iter()
            .any(|method| definers.contains(method));
        if !copies {
            return;
        }
        let Some((first, sources)) = call.arguments.split_first() else {
            return;
        };
        let Some(target) = first.as_expression().filter(|target| !is_fresh(target)) else {
            return;
        };
        let names_only =
            self.flow && self.writes_only_its_names(call) && !self.writes_reached(target, None);
        for source in sources.iter().filter_map(whole_argument) {
            for name in self.source_names(source) {
                self.judge_named_definition(target, name, names_only);
            }
        }
    }

    fn judge_named_definition(&mut self, target: &Expression<'_>, name: String, names_only: bool) {
        self.owner_written |= owns_a_definer(&name);
        if self.writes_window_name(target, &name) {
            self.not_allowed();
        }
        if !self.writes_reached(target, Some(&name)) {
            return;
        }
        if names_only && !owns_a_definer(&name) {
            self.names_defined.insert(name);
        } else {
            self.aliased();
        }
    }
}
