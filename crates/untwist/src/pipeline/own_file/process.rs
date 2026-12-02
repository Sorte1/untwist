use oxc_ast::ast::*;
use oxc_syntax::operator::UnaryOperator;
use untwist_core::visit_js::{walk_js, VisitJs};

use super::flow::{Flow, Key};
use super::paths::{callee_name, text_of, Paths};
use super::{COMMANDS, COPIES, PATH_READS};

const PATH_FIELDS: [&str; 2] = ["argv", "mainModule"];
const URL_READ: &str = "fetch";
const REQUIRE: &str = "require";
const LOADER_MEMBERS: [&str; 3] = ["require", "getBuiltinModule", "mainModule"];
const NODE_SCHEME: &str = "node:";
const FILE_MODULES: [&str; 6] = [
    "fs",
    "fs/promises",
    "child_process",
    "module",
    "process",
    "vm",
];

fn names_a_node_module(specifier: &str) -> bool {
    specifier.starts_with(NODE_SCHEME) || FILE_MODULES.contains(&specifier)
}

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
    flow: &'k Flow<'a, 's>,
    paths: Paths<'k, 'a, 's>,
    escaped: bool,
    reads: bool,
    loads: bool,
}

impl<'k, 'a, 's> Escapes<'k, 'a, 's> {
    pub(super) fn new(flow: &'k Flow<'a, 's>) -> Self {
        Self {
            flow,
            paths: Paths::new(flow, None),
            escaped: false,
            reads: false,
            loads: false,
        }
    }

    pub(super) fn found(&self) -> bool {
        self.escaped && self.reads && self.loads
    }

    fn loader_member(&mut self, name: &str) {
        self.loads |= LOADER_MEMBERS.contains(&name);
    }
}

impl<'a> VisitJs<'a> for Escapes<'_, 'a, '_> {
    untwist_core::hooks!(
        visit_expression,
        visit_static_member_expression,
        visit_computed_member_expression,
        visit_unary_expression,
        visit_variable_declarator,
        visit_call_expression,
        visit_identifier_reference,
        visit_import_declaration,
        visit_import_expression
    );

    fn visit_expression(&mut self, it: &Expression<'a>) {
        if self.paths.process(it) {
            self.escaped = true;
            return;
        }
        walk_js::walk_expression(self, it);
    }

    fn visit_static_member_expression(&mut self, it: &StaticMemberExpression<'a>) {
        self.loader_member(it.property.name.as_str());
        if !self.paths.process(&it.object) {
            walk_js::walk_static_member_expression(self, it);
        }
    }

    fn visit_computed_member_expression(&mut self, it: &ComputedMemberExpression<'a>) {
        let constant = match &it.expression {
            Expression::StringLiteral(key) => {
                self.loader_member(key.value.as_str().unwrap_or_default());
                true
            }
            _ => false,
        };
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

    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        self.loads |= it.name == REQUIRE && self.flow.read(it) == Key::Name(REQUIRE);
    }

    fn visit_import_declaration(&mut self, it: &ImportDeclaration<'a>) {
        self.loads |= it.source.value.as_str().is_some_and(names_a_node_module);
        walk_js::walk_import_declaration(self, it);
    }

    fn visit_import_expression(&mut self, it: &ImportExpression<'a>) {
        self.loads |= text_of(&it.source).is_some_and(|text| names_a_node_module(&text));
        walk_js::walk_import_expression(self, it);
    }
}
