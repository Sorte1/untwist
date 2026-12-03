use oxc_ast::ast::*;
use oxc_syntax::operator::UnaryOperator;
use untwist_core::visit_js::{walk_js, VisitJs};

use super::flow::{Flow, Key, Reader};
use super::modules::{fs_module, read_name, Holder, Modules};
use super::paths::{callee_name, member, text_of, Paths};

const PATH_FIELDS: [&str; 2] = ["argv", "mainModule"];
const REQUIRE: &str = "require";
const LOADER_MEMBERS: [&str; 4] = ["require", "getBuiltinModule", "mainModule", "_load"];
const NODE_SCHEME: &str = "node:";
const PROCESS_FIELD: &str = "process";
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

fn names_process(pattern: &BindingPattern<'_>) -> bool {
    let BindingPattern::ObjectPattern(object) = pattern else {
        return false;
    };
    object.rest.is_some()
        || object.properties.iter().any(|property| {
            property.computed
                || property
                    .key
                    .static_name()
                    .is_some_and(|key| key.as_js_str().as_str() == Some(PROCESS_FIELD))
        })
}

fn assigns_process(target: &AssignmentTarget<'_>) -> bool {
    let AssignmentTarget::ObjectAssignmentTarget(object) = target else {
        return false;
    };
    object.rest.is_some()
        || object.properties.iter().any(|property| match property {
            AssignmentTargetProperty::AssignmentTargetPropertyIdentifier(id) => {
                id.binding.name == PROCESS_FIELD
            }
            AssignmentTargetProperty::AssignmentTargetPropertyProperty(property) => {
                property.computed
                    || property
                        .name
                        .static_name()
                        .is_some_and(|key| key.as_js_str().as_str() == Some(PROCESS_FIELD))
            }
        })
}

fn a_promise(expression: &Expression<'_>) -> bool {
    matches!(
        expression.without_parentheses(),
        Expression::ImportExpression(_)
    )
}

pub(super) struct Escapes<'k, 'a, 's> {
    flow: &'k Flow<'a, 's>,
    paths: Paths<'k, 'a, 's>,
    fields: bool,
    escaped: bool,
    loads: bool,
    modules: Modules<'a>,
}

impl<'k, 'a, 's> Escapes<'k, 'a, 's> {
    pub(super) fn new(flow: &'k Flow<'a, 's>, fields: bool) -> Self {
        Self {
            flow,
            paths: Paths::new(flow, None),
            fields,
            escaped: false,
            loads: false,
            modules: Modules::default(),
        }
    }

    pub(super) fn found(&self) -> bool {
        self.escaped && self.loads && self.modules.reads()
    }

    pub(super) fn has_readers(&self) -> bool {
        self.modules.has_readers()
    }

    pub(super) fn reader(&self, reader: &Reader<'a>) -> bool {
        match reader {
            Reader::Binding(key) => self.modules.reader_key(key),
            Reader::Property(name) => self.modules.field_reader(name),
        }
    }

    fn loader_member(&mut self, name: &str) {
        self.loads |= LOADER_MEMBERS.contains(&name);
    }

    fn field(&mut self, object: &Expression<'a>, name: &str) -> bool {
        let on_process = self.paths.process(object);
        let path = self.fields && PATH_FIELDS.contains(&name);
        self.escaped |= on_process && (path || a_promise(object));
        on_process
    }

    fn holder(&self, expression: &Expression<'a>) -> Holder<'a> {
        self.modules.holder(self.flow, expression)
    }

    fn call(&mut self, it: &CallExpression<'a>) {
        let callee = match member(&it.callee) {
            Some((object, "call" | "apply")) => object,
            _ => &it.callee,
        };
        let renamed = match callee.without_parentheses() {
            Expression::Identifier(id) => self.modules.reader_key(&self.flow.read(id)),
            Expression::StaticMemberExpression(member) => {
                self.modules.field_reader(member.property.name.as_str())
            }
            _ => false,
        };
        if renamed || callee_name(callee).is_some_and(read_name) {
            let holder = self.modules.callee(self.flow, callee);
            self.modules.count(holder);
        }
    }

    fn holds_reader(&mut self, key: Key<'a>, value: &Expression<'a>) {
        if self.modules.reader_value(self.flow, value) {
            self.modules.add_reader(key);
        }
    }

    fn bind(&mut self, pattern: &BindingPattern<'a>, init: &Expression<'a>) {
        let holder = self.holder(init);
        match pattern {
            BindingPattern::BindingIdentifier(id) => {
                let key = self.flow.bound(id);
                self.modules.bind(key, holder);
                self.holds_reader(key, init);
            }
            BindingPattern::ObjectPattern(object) => {
                for property in &object.properties {
                    let (Some(name), BindingPattern::BindingIdentifier(id)) =
                        (property.key.static_name(), &property.value)
                    else {
                        continue;
                    };
                    let name = name.as_js_str().as_str().unwrap_or_default().to_string();
                    self.modules.field(self.flow.bound(id), &name, holder);
                }
            }
            _ => {}
        }
    }
}

impl<'a> VisitJs<'a> for Escapes<'_, 'a, '_> {
    untwist_core::hooks!(
        visit_expression,
        visit_static_member_expression,
        visit_computed_member_expression,
        visit_unary_expression,
        visit_variable_declarator,
        visit_assignment_expression,
        visit_call_expression,
        visit_identifier_reference,
        visit_import_declaration,
        visit_import_expression,
        visit_object_property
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
        if !self.field(&it.object, it.property.name.as_str()) {
            walk_js::walk_static_member_expression(self, it);
        }
    }

    fn visit_computed_member_expression(&mut self, it: &ComputedMemberExpression<'a>) {
        let key = match &it.expression {
            Expression::StringLiteral(key) => key.value.as_str(),
            _ => None,
        };
        if let Some(key) = key {
            self.loader_member(key);
        }
        if !key.is_some_and(|key| self.field(&it.object, key)) {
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
        let Some(init) = &it.init else {
            return walk_js::walk_variable_declarator(self, it);
        };
        self.bind(&it.id, init);
        self.escaped |= self.paths.global_object(init) && names_process(&it.id);
        match self.paths.process(init) && names_no_path(&it.id) {
            true => self.visit_binding_pattern(&it.id),
            false => walk_js::walk_variable_declarator(self, it),
        }
    }

    fn visit_assignment_expression(&mut self, it: &AssignmentExpression<'a>) {
        if let AssignmentTarget::AssignmentTargetIdentifier(id) = &it.left {
            let holder = self.holder(&it.right);
            let key = self.flow.read(id);
            self.modules.bind(key, holder);
            self.holds_reader(key, &it.right);
        }
        self.escaped |= self.paths.global_object(&it.right) && assigns_process(&it.left);
        walk_js::walk_assignment_expression(self, it);
    }

    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        self.call(it);
        walk_js::walk_call_expression(self, it);
    }

    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        self.loads |= it.name == REQUIRE && self.flow.read(it) == Key::Name(REQUIRE);
    }

    fn visit_import_declaration(&mut self, it: &ImportDeclaration<'a>) {
        let source = it.source.value.as_str();
        self.loads |= source.is_some_and(names_a_node_module);
        if source.is_some_and(fs_module) {
            self.imported(it);
        }
        walk_js::walk_import_declaration(self, it);
    }

    fn visit_object_property(&mut self, it: &ObjectProperty<'a>) {
        if let PropertyKey::StaticIdentifier(key) = &it.key {
            if self.modules.reader_value(self.flow, &it.value) {
                self.modules.add_field(key.name.as_str());
            }
        }
        walk_js::walk_object_property(self, it);
    }

    fn visit_import_expression(&mut self, it: &ImportExpression<'a>) {
        self.loads |= text_of(&it.source).is_some_and(|text| names_a_node_module(&text));
        walk_js::walk_import_expression(self, it);
    }
}

impl<'a> Escapes<'_, 'a, '_> {
    fn imported(&mut self, it: &ImportDeclaration<'a>) {
        for specifier in it.specifiers.iter().flatten() {
            match specifier {
                ImportDeclarationSpecifier::ImportSpecifier(named) => {
                    let name = named.imported.name().as_str().to_string();
                    let key = self.flow.bound(&named.local);
                    self.modules.field(key, &name, Holder::Module);
                }
                ImportDeclarationSpecifier::ImportDefaultSpecifier(default) => self
                    .modules
                    .bind(self.flow.bound(&default.local), Holder::Module),
                ImportDeclarationSpecifier::ImportNamespaceSpecifier(all) => self
                    .modules
                    .bind(self.flow.bound(&all.local), Holder::Module),
            }
        }
    }
}
