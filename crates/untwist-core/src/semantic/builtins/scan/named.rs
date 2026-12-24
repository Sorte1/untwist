use oxc_ast::ast::*;

use super::definers::{definer_named, each_value, symbol_of};
use super::fresh::is_fresh;
use super::held::{held_names, Facts, Names};
use super::reach::{member_of, Key};
use super::Scan;

const ASSIGN: &str = "assign";

const DEFINE_PROPERTIES: &str = "defineProperties";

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

fn is_plain_literal(source: &Expression<'_>) -> bool {
    match source.without_parentheses() {
        Expression::ObjectExpression(object) => object.properties.iter().all(is_literal_key),
        _ => false,
    }
}

fn has_literal_descriptors(source: &Expression<'_>) -> bool {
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

fn writes_only_its_names(call: &CallExpression<'_>, method: &str) -> bool {
    let mut parts = call.arguments.iter().map(Argument::as_expression);
    let target = parts.next().flatten();
    target.is_some_and(|target| !may_be_a_prototype(target))
        && parts.all(|source| {
            source.is_some_and(|source| {
                is_plain_literal(source) && (method == ASSIGN || has_literal_descriptors(source))
            })
        })
}

fn whole_argument<'e, 'a>(argument: &'e Argument<'a>) -> Option<&'e Expression<'a>> {
    match argument {
        Argument::SpreadElement(spread) => Some(&spread.argument),
        other => other.as_expression(),
    }
}

impl Scan<'_> {
    fn source_names(&self, source: &Expression<'_>) -> Vec<String> {
        let facts = Facts {
            scoping: self.scoping,
            consts: &self.constants().keys,
        };
        let names = Names::of(source, facts);
        if !names.has_links() {
            return names.known();
        }
        let held = self.held.get_or_init(|| {
            self.record("held");
            held_names(self.program, facts)
        });
        names.follow(held)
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
        let Some(method) = definers
            .iter()
            .find(|method| [ASSIGN, DEFINE_PROPERTIES].contains(method))
        else {
            return;
        };
        let Some((first, sources)) = call.arguments.split_first() else {
            return;
        };
        let Some(target) = first.as_expression().filter(|target| !is_fresh(target)) else {
            return;
        };
        let names_only =
            self.flow && self.is_definer(&call.callee) && writes_only_its_names(call, method);
        for source in sources.iter().filter_map(whole_argument) {
            for name in self.source_names(source) {
                self.judge_named_definition(target, name, names_only);
            }
        }
    }

    fn judge_named_definition(&mut self, target: &Expression<'_>, name: String, names_only: bool) {
        if self.writes_window_name(target, &name) {
            self.not_allowed();
        }
        if !self.writes_reached(target, Some(&name)) {
            return;
        }
        if names_only && !self.writes_reached(target, None) {
            self.names_defined.insert(name);
        } else {
            self.aliased();
        }
    }
}
