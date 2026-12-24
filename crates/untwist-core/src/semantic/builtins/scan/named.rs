use oxc_ast::ast::*;

use super::fresh::is_fresh;
use super::reach::{member_of, Key};
use super::Scan;

const ASSIGN: &str = "assign";

const DEFINE_PROPERTIES: &str = "defineProperties";

const PROTOTYPE_KEYS: [&str; 3] = ["prototype", "constructor", "__proto__"];

fn object_keys<'e, 'a>(source: &'e Expression<'a>, keys: &mut Vec<&'e PropertyKey<'a>>) {
    match source.without_parentheses() {
        Expression::ObjectExpression(object) => {
            for property in &object.properties {
                match property {
                    ObjectPropertyKind::ObjectProperty(property) => keys.push(&property.key),
                    ObjectPropertyKind::SpreadProperty(spread) => {
                        object_keys(&spread.argument, keys);
                    }
                }
            }
        }
        Expression::ConditionalExpression(choice) => {
            object_keys(&choice.consequent, keys);
            object_keys(&choice.alternate, keys);
        }
        Expression::LogicalExpression(logical) => {
            object_keys(&logical.left, keys);
            object_keys(&logical.right, keys);
        }
        _ => {}
    }
}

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

impl Scan<'_> {
    fn key_name(&self, key: &PropertyKey<'_>) -> Option<String> {
        match key.static_name() {
            Some(name) => name.as_str().map(str::to_string),
            None => key.as_expression().and_then(|key| self.known_key(key)),
        }
    }

    pub(super) fn judge_named_definitions(&mut self, call: &CallExpression<'_>) -> bool {
        let Some(method) = self
            .definer_like(&call.callee)
            .filter(|method| [ASSIGN, DEFINE_PROPERTIES].contains(method))
        else {
            return false;
        };
        let mut parts = call.arguments.iter().map(Argument::as_expression);
        let Some(target) = parts.next().flatten().filter(|target| !is_fresh(target)) else {
            return false;
        };
        let mut keys = Vec::new();
        for source in parts.flatten() {
            object_keys(source, &mut keys);
        }
        let names_only =
            self.flow && self.is_definer(&call.callee) && writes_only_its_names(call, method);
        for key in keys {
            if let Some(name) = self.key_name(key) {
                self.judge_named_definition(target, name, names_only);
            }
        }
        names_only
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
