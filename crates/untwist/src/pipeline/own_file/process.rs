use oxc_ast::ast::*;
use oxc_syntax::operator::UnaryOperator;
use untwist_core::visit_js::{walk_js, VisitJs};

use super::flow::Flow;
use super::paths::{callee_name, Paths};
use super::{COMMANDS, COPIES, PATH_READS};

const PATH_FIELDS: [&str; 2] = ["argv", "mainModule"];
const URL_READ: &str = "fetch";

fn reads_a_path(call: &CallExpression<'_>) -> bool {
    callee_name(&call.callee).is_some_and(|name| {
        let file_read = PATH_READS.contains(&name) && name != URL_READ;
        file_read || COPIES.contains(&name) || COMMANDS.contains(&name)
    })
}

fn names_no_path(pattern: &BindingPattern<'_>) -> bool {
    let BindingPattern::ObjectPattern(object) = pattern else {
        return false;
    };
    object.rest.is_none()
        && object.properties.iter().all(|property| {
            !property.computed
                && property
                    .key
                    .static_name()
                    .and_then(|key| key.as_js_str().as_str().map(str::to_string))
                    .is_some_and(|key| !PATH_FIELDS.contains(&key.as_str()))
        })
}

pub(super) struct Escapes<'k, 'a, 's> {
    paths: Paths<'k, 'a, 's>,
    escaped: bool,
    reads: bool,
}

impl<'k, 'a, 's> Escapes<'k, 'a, 's> {
    pub(super) fn new(flow: &'k Flow<'a, 's>) -> Self {
        Self {
            paths: Paths::new(flow, None),
            escaped: false,
            reads: false,
        }
    }

    pub(super) fn found(&self) -> bool {
        self.escaped && self.reads
    }
}

impl<'a> VisitJs<'a> for Escapes<'_, 'a, '_> {
    untwist_core::hooks!(
        visit_expression,
        visit_static_member_expression,
        visit_computed_member_expression,
        visit_unary_expression,
        visit_variable_declarator,
        visit_call_expression
    );

    fn visit_expression(&mut self, it: &Expression<'a>) {
        if self.paths.process(it) {
            self.escaped = true;
            return;
        }
        walk_js::walk_expression(self, it);
    }

    fn visit_static_member_expression(&mut self, it: &StaticMemberExpression<'a>) {
        if !self.paths.process(&it.object) {
            walk_js::walk_static_member_expression(self, it);
        }
    }

    fn visit_computed_member_expression(&mut self, it: &ComputedMemberExpression<'a>) {
        let constant = matches!(it.expression, Expression::StringLiteral(_));
        if !constant || !self.paths.process(&it.object) {
            walk_js::walk_computed_member_expression(self, it);
        }
    }

    fn visit_unary_expression(&mut self, it: &UnaryExpression<'a>) {
        let probe = it.operator == UnaryOperator::Typeof && self.paths.process(&it.argument);
        if !probe {
            walk_js::walk_unary_expression(self, it);
        }
    }

    fn visit_variable_declarator(&mut self, it: &VariableDeclarator<'a>) {
        match &it.init {
            Some(init) if self.paths.process(init) && names_no_path(&it.id) => {
                self.visit_binding_pattern(&it.id)
            }
            _ => walk_js::walk_variable_declarator(self, it),
        }
    }

    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        self.reads |= reads_a_path(it);
        walk_js::walk_call_expression(self, it);
    }
}
