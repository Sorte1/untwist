use std::collections::HashSet;

use oxc_ast::ast::*;
use untwist_core::visit_js::VisitJs;

use super::flow::{Key, Params, Reader};
use super::paths::Paths;
use super::scan::{Mode, Scan};

const THEN: &str = "then";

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

    pub(super) fn pattern(&mut self, pattern: &BindingPattern<'a>, value: &Expression<'a>) {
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
