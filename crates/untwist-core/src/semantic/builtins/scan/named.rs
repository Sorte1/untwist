use oxc_ast::ast::*;

use super::fresh::is_fresh;
use super::Scan;

const ASSIGN: &str = "assign";

const DEFINE_PROPERTIES: &str = "defineProperties";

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

impl Scan<'_> {
    fn key_name(&self, key: &PropertyKey<'_>) -> Option<String> {
        match key.static_name() {
            Some(name) => name.as_str().map(str::to_string),
            None => key.as_expression().and_then(|key| self.known_key(key)),
        }
    }

    pub(super) fn judge_named_definitions(&mut self, call: &CallExpression<'_>) {
        let sources = match self.definer_like(&call.callee) {
            Some(ASSIGN) => usize::MAX,
            Some(DEFINE_PROPERTIES) => 1,
            _ => return,
        };
        let mut parts = call.arguments.iter().map(Argument::as_expression);
        let Some(Some(target)) = parts.next() else {
            return;
        };
        if is_fresh(target) {
            return;
        }
        let mut keys = Vec::new();
        for source in parts.take(sources).flatten() {
            object_keys(source, &mut keys);
        }
        for key in keys {
            if let Some(name) = self.key_name(key) {
                self.judge_named_definition(target, &name);
            }
        }
    }

    fn judge_named_definition(&mut self, target: &Expression<'_>, name: &str) {
        if self.writes_window_name(target, name) {
            self.not_allowed();
        }
        if self.writes_reached(target, Some(name)) {
            self.aliased();
        }
    }
}
