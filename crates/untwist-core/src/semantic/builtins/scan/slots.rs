use oxc_ast::ast::*;

use super::allow::Root;
use super::reach::Key;
use super::{Scan, PRIMITIVE_GLOBALS};

impl Scan<'_> {
    pub(super) fn visits_a_primitive_slot(
        &mut self,
        object: &Expression<'_>,
        key: Key<'_>,
    ) -> bool {
        let Key::Name(name) = key else {
            return false;
        };
        let branching = matches!(
            object,
            Expression::ConditionalExpression(_)
                | Expression::LogicalExpression(_)
                | Expression::SequenceExpression(_)
        );
        if !branching || !PRIMITIVE_GLOBALS.contains(&name) {
            return false;
        }
        self.visit_primitive_slot(object, key);
        true
    }

    fn visit_primitive_slot(&mut self, object: &Expression<'_>, key: Key<'_>) {
        match object.without_parentheses() {
            Expression::ConditionalExpression(conditional) => {
                self.visit_unless_root(&conditional.test);
                self.visit_primitive_slot(&conditional.consequent, key);
                self.visit_primitive_slot(&conditional.alternate, key);
            }
            Expression::LogicalExpression(logical) => {
                self.visit_primitive_slot(&logical.left, key);
                self.visit_primitive_slot(&logical.right, key);
            }
            Expression::SequenceExpression(sequence) => {
                if let Some((last, discarded)) = sequence.expressions.split_last() {
                    discarded
                        .iter()
                        .for_each(|expression| self.visit_unless_root(expression));
                    self.visit_primitive_slot(last, key);
                }
            }
            leaf if self.allow_root(leaf) == Some(Root::Global) => {}
            leaf => self.visit_member_object(leaf, key),
        }
    }
}
