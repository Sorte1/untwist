use std::collections::HashSet;

use oxc_ast::ast::*;
use untwist_core::visit_js::VisitJs;

use super::flow::{Key, Params, Reader};
use super::paths::{callee_name, text_of, Paths, PROCESS, PROCESS_MODULES, REQUIRE, URL};
use super::scan::{Mode, Scan};
use super::{COPIES, PATH_READS};

const THEN: &str = "then";
const URL_MODULES: [&str; 2] = ["url", "node:url"];
const ARGV: &str = "argv";
const MAIN_MODULE: &str = "mainModule";

fn required(value: &Expression<'_>) -> Option<String> {
    let Expression::CallExpression(call) = value.without_parentheses() else {
        return None;
    };
    if callee_name(&call.callee) != Some(REQUIRE) {
        return None;
    }
    match call.arguments.as_slice() {
        [argument] => argument.as_expression().and_then(text_of),
        _ => None,
    }
}

fn is_read(name: &str) -> bool {
    PATH_READS.contains(&name) || COPIES.contains(&name)
}

fn function_params<'k, 'a>(expression: &'k Expression<'a>) -> Option<&'k FormalParameters<'a>> {
    match expression.without_parentheses() {
        Expression::FunctionExpression(function) => Some(&function.params),
        Expression::ArrowFunctionExpression(arrow) => Some(&arrow.params),
        _ => None,
    }
}

enum Body<'k, 'a> {
    Function(Option<&'k FunctionBody<'a>>),
    Arrow(&'k ArrowFunctionBody<'a>),
}

impl<'a> Scan<'_, 'a, '_> {
    fn reader(&mut self, reader: Reader<'a>, params: &FormalParameters<'a>, body: Body<'_, 'a>) {
        if self.flow.has_reader(reader) || self.added.has_reader(reader) {
            return;
        }
        let keys: Params<'a> = self.flow.param_keys(params).into_iter().collect();
        if keys.is_empty() {
            return;
        }
        let mut uses = Scan::new(self.flow, Mode::Reader(&keys));
        match body {
            Body::Function(Some(body)) => uses.visit_function_body(body),
            Body::Function(None) => return,
            Body::Arrow(body) => uses.visit_arrow_function_body(body),
        }
        if !uses.found {
            return;
        }
        match reader {
            Reader::Binding(key) => self.added.readers.insert(key),
            Reader::Property(name) => self.added.reader_properties.insert(name),
        };
    }

    fn function_value(&mut self, reader: Reader<'a>, value: &Expression<'a>) {
        match value.without_parentheses() {
            Expression::FunctionExpression(function) => {
                self.reader(
                    reader,
                    &function.params,
                    Body::Function(function.body.as_deref()),
                );
            }
            Expression::ArrowFunctionExpression(arrow) => {
                self.reader(reader, &arrow.params, Body::Arrow(&arrow.body));
            }
            _ => {}
        }
    }

    fn add(set: &mut HashSet<Key<'a>>, known: &HashSet<Key<'a>>, key: Key<'a>) {
        if !known.contains(&key) {
            set.insert(key);
        }
    }

    fn name(&mut self, key: Key<'a>, value: &Expression<'a>) {
        let paths = Paths::new(self.flow, None);
        if paths.own(value) {
            Self::add(&mut self.added.own, &self.flow.own, key);
        }
        if paths.host(value) {
            Self::add(&mut self.added.hosts, &self.flow.hosts, key);
        }
        if paths.argv(value) {
            Self::add(&mut self.added.argvs, &self.flow.argvs, key);
        }
        if self.flow.carries(value) {
            Self::add(&mut self.added.content, &self.flow.content, key);
        }
        if paths.mentions(value) {
            Self::add(&mut self.added.named, &self.flow.named, key);
        }
        self.function_value(Reader::Binding(key), value);
    }

    fn property(&mut self, name: &'a str, value: &Expression<'a>) {
        let known = self.flow.properties.contains(name);
        if !known && Paths::new(self.flow, None).own(value) {
            self.added.properties.insert(name);
        }
        self.function_value(Reader::Property(name), value);
    }

    fn content(&mut self, keys: impl IntoIterator<Item = Key<'a>>) {
        for key in keys {
            Self::add(&mut self.added.content, &self.flow.content, key);
        }
    }

    fn alias(&mut self, key: Key<'a>, name: &'static str) {
        if !self.flow.aliases.contains_key(&key) {
            self.added.aliases.insert(key, name);
        }
    }

    fn read_alias(&mut self, key: Key<'a>) {
        if !self.flow.readers.contains(&key) {
            self.added.readers.insert(key);
        }
    }

    fn module_fields(&mut self, pattern: &BindingPattern<'a>, module: &str) {
        let BindingPattern::ObjectPattern(object) = pattern else {
            return;
        };
        for property in &object.properties {
            let Some(field) = property.key.static_name() else {
                continue;
            };
            let field = field.as_js_str().as_str().unwrap_or_default().to_string();
            let BindingPattern::BindingIdentifier(id) = &property.value else {
                continue;
            };
            let key = self.flow.bound(id);
            if URL_MODULES.contains(&module) && field == URL {
                self.alias(key, URL);
            }
            if is_read(&field) {
                self.read_alias(key);
            }
            self.process_field(key, module, &field);
        }
    }

    fn process_field(&mut self, key: Key<'a>, module: &str, field: &str) {
        if !PROCESS_MODULES.contains(&module) {
            return;
        }
        if field == ARGV {
            Self::add(&mut self.added.argvs, &self.flow.argvs, key);
        }
        if field == MAIN_MODULE {
            Self::add(&mut self.added.hosts, &self.flow.hosts, key);
        }
    }

    fn required_names(&mut self, pattern: &BindingPattern<'a>, value: &Expression<'a>) {
        if let BindingPattern::BindingIdentifier(id) = pattern {
            let key = self.flow.bound(id);
            if required(value).is_some_and(|module| PROCESS_MODULES.contains(&module.as_str())) {
                self.alias(key, PROCESS);
            }
            if callee_name(value).is_some_and(is_read)
                && !matches!(value.without_parentheses(), Expression::Identifier(_))
            {
                self.read_alias(key);
            }
            return;
        }
        if let Some(module) = required(value) {
            self.module_fields(pattern, &module);
        }
    }

    pub(super) fn imported(&mut self, it: &ImportDeclaration<'a>) {
        let Some(module) = it.source.value.as_str() else {
            return;
        };
        let Some(specifiers) = &it.specifiers else {
            return;
        };
        for specifier in specifiers {
            let (local, field) = match specifier {
                ImportDeclarationSpecifier::ImportSpecifier(named) => {
                    (&named.local, Some(named.imported.name()))
                }
                ImportDeclarationSpecifier::ImportDefaultSpecifier(default) => {
                    (&default.local, None)
                }
                ImportDeclarationSpecifier::ImportNamespaceSpecifier(all) => (&all.local, None),
            };
            let key = self.flow.bound(local);
            let field = field.map(|field| field.as_str());
            if PROCESS_MODULES.contains(&module) && field.is_none_or(|field| field == "default") {
                self.alias(key, PROCESS);
            }
            if URL_MODULES.contains(&module) && field == Some(URL) {
                self.alias(key, URL);
            }
            if field.is_some_and(is_read) {
                self.read_alias(key);
            }
            if let Some(field) = field {
                self.process_field(key, module, field);
            }
        }
    }

    pub(super) fn pattern(&mut self, pattern: &BindingPattern<'a>, value: &Expression<'a>) {
        self.required_names(pattern, value);
        if let BindingPattern::BindingIdentifier(id) = pattern {
            return self.name(self.flow.bound(id), value);
        }
        for (key, own) in Paths::new(self.flow, None).destructured(pattern, value) {
            if own {
                Self::add(&mut self.added.own, &self.flow.own, key);
            }
        }
        if self.flow.carries(value) {
            let keys: Vec<Key<'a>> = pattern
                .get_binding_identifiers()
                .into_iter()
                .map(|id| self.flow.bound(id))
                .collect();
            self.content(keys);
        }
    }

    pub(super) fn callbacks(&mut self, it: &CallExpression<'a>) {
        let fed = match self.flow.source(it, None) {
            Some(_) => true,
            None => matches!(
                it.callee.without_parentheses(),
                Expression::StaticMemberExpression(member)
                    if member.property.name == THEN && self.flow.carries(&member.object)
            ),
        };
        if !fed {
            return;
        }
        let keys: Vec<Key<'a>> = it
            .arguments
            .iter()
            .filter_map(Argument::as_expression)
            .filter_map(function_params)
            .flat_map(|params| self.flow.param_keys(params))
            .collect();
        self.content(keys);
    }

    pub(super) fn loop_left(&mut self, left: &ForStatementLeft<'a>, right: &Expression<'a>) {
        if !self.flow.carries(right) {
            return;
        }
        let keys: Vec<Key<'a>> = match left {
            ForStatementLeft::VariableDeclaration(declaration) => declaration
                .declarations
                .iter()
                .flat_map(|declarator| declarator.id.get_binding_identifiers())
                .map(|id| self.flow.bound(id))
                .collect(),
            ForStatementLeft::AssignmentTargetIdentifier(id) => vec![self.flow.read(id)],
            _ => Vec::new(),
        };
        self.content(keys);
    }
    pub(super) fn declared_function(&mut self, it: &Function<'a>) {
        if let Some(id) = &it.id {
            let key = self.flow.bound(id);
            self.reader(
                Reader::Binding(key),
                &it.params,
                Body::Function(it.body.as_deref()),
            );
        }
    }

    pub(super) fn assigned(&mut self, it: &AssignmentExpression<'a>) {
        match &it.left {
            AssignmentTarget::AssignmentTargetIdentifier(id) => {
                self.name(self.flow.read(id), &it.right);
            }
            AssignmentTarget::StaticMemberExpression(member) => {
                self.property(member.property.name.as_str(), &it.right);
            }
            _ => {}
        }
    }

    pub(super) fn object_property(&mut self, it: &ObjectProperty<'a>) {
        if let PropertyKey::StaticIdentifier(key) = &it.key {
            self.property(key.name.as_str(), &it.value);
        }
        if let PropertyKey::StringLiteral(key) = &it.key {
            if let Some(name) = key.value.as_str() {
                self.property(name, &it.value);
            }
        }
    }
}
