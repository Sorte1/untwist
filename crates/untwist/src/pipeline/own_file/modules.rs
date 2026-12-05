use std::collections::HashSet;

use oxc_ast::ast::*;

use super::flow::{Flow, Key};
use super::paths::{callee_name, member, text_of};
use super::{COMMANDS, COPIES, PATH_READS};

const URL_READ: &str = "fetch";
const NODE_SCHEME: &str = "node:";
const FS_MODULES: [&str; 3] = ["fs", "fs/promises", "child_process"];
const MODULE_FIELDS: [&str; 2] = ["promises", "default"];
const LOADERS: [&str; 3] = ["require", "getBuiltinModule", "_load"];
const PROMISIFY: &str = "promisify";
const BIND: &str = "bind";
const PLAIN_GLOBALS: [&str; 6] = [
    "window",
    "self",
    "document",
    "globalThis",
    "global",
    "navigator",
];

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Holder<'a> {
    Module,
    Binding(Key<'a>),
    Plain,
    Unknown,
}

pub(super) fn fs_module(specifier: &str) -> bool {
    FS_MODULES.contains(&specifier.strip_prefix(NODE_SCHEME).unwrap_or(specifier))
}

pub(super) fn read_name(name: &str) -> bool {
    (PATH_READS.contains(&name) && name != URL_READ)
        || COPIES.contains(&name)
        || COMMANDS.contains(&name)
}

fn loads_a_file_module(call: &CallExpression<'_>) -> bool {
    callee_name(&call.callee).is_some_and(|name| LOADERS.contains(&name))
        && matches!(
            call.arguments.as_slice(),
            [only] if only.as_expression().and_then(text_of).is_some_and(|text| fs_module(&text))
        )
}

pub(super) fn plain_callee<'a>(flow: &Flow<'a, '_>, callee: &Expression<'a>) -> bool {
    Modules::default().callee(flow, callee) == Holder::Plain
}

#[derive(Default)]
pub(super) struct Modules<'a> {
    modules: HashSet<Key<'a>>,
    readers: HashSet<Key<'a>>,
    fields: HashSet<&'a str>,
    candidates: Vec<Key<'a>>,
    proven: bool,
    doubtful: bool,
}

impl<'a> Modules<'a> {
    pub(super) fn holder(&self, flow: &Flow<'a, '_>, expression: &Expression<'a>) -> Holder<'a> {
        match expression.without_parentheses() {
            Expression::Identifier(id) => match flow.read(id) {
                Key::Name(name) if PLAIN_GLOBALS.contains(&name) && flow.scoped() => Holder::Plain,
                key if self.modules.contains(&key) => Holder::Module,
                key => Holder::Binding(key),
            },
            Expression::AwaitExpression(wait) => self.holder(flow, &wait.argument),
            Expression::ImportExpression(import) => {
                match text_of(&import.source).is_some_and(|text| fs_module(&text)) {
                    true => Holder::Module,
                    false => Holder::Unknown,
                }
            }
            Expression::CallExpression(call) if loads_a_file_module(call) => Holder::Module,
            Expression::RegExpLiteral(_)
            | Expression::StringLiteral(_)
            | Expression::TemplateLiteral(_)
            | Expression::NumericLiteral(_)
            | Expression::BooleanLiteral(_) => Holder::Plain,
            other => match member(other) {
                Some((object, field)) if MODULE_FIELDS.contains(&field) => {
                    self.holder(flow, object)
                }
                _ => Holder::Unknown,
            },
        }
    }

    pub(super) fn callee(&self, flow: &Flow<'a, '_>, callee: &Expression<'a>) -> Holder<'a> {
        match callee.without_parentheses() {
            Expression::Identifier(id) => match flow.read(id) {
                key if self.readers.contains(&key) => Holder::Module,
                key => Holder::Binding(key),
            },
            Expression::SequenceExpression(sequence) => sequence
                .expressions
                .last()
                .map_or(Holder::Unknown, |last| self.callee(flow, last)),
            Expression::CallExpression(call) if callee_name(&call.callee) == Some(PROMISIFY) => {
                call.arguments
                    .first()
                    .and_then(Argument::as_expression)
                    .map_or(Holder::Unknown, |inner| self.callee(flow, inner))
            }
            other => match member(other) {
                Some((object, _)) => self.holder(flow, object),
                None => Holder::Unknown,
            },
        }
    }

    pub(super) fn count(&mut self, holder: Holder<'a>) {
        match holder {
            Holder::Module => self.proven = true,
            Holder::Binding(key) => self.candidates.push(key),
            Holder::Unknown => self.doubtful = true,
            Holder::Plain => {}
        }
    }

    pub(super) fn bind(&mut self, key: Key<'a>, holder: Holder<'a>) {
        let module = match holder {
            Holder::Module => true,
            Holder::Binding(from) => self.modules.contains(&from),
            _ => false,
        };
        if module {
            self.modules.insert(key);
        }
    }

    pub(super) fn reader_value(&self, flow: &Flow<'a, '_>, value: &Expression<'a>) -> bool {
        match value.without_parentheses() {
            Expression::Identifier(id) => self.readers.contains(&flow.read(id)),
            Expression::CallExpression(call) => match member(&call.callee) {
                Some((object, BIND)) => self.reader_value(flow, object),
                _ => {
                    callee_name(&call.callee) == Some(PROMISIFY)
                        && call
                            .arguments
                            .first()
                            .and_then(Argument::as_expression)
                            .is_some_and(|inner| self.reader_value(flow, inner))
                }
            },
            other => matches!(
                member(other),
                Some((object, name)) if read_name(name) && self.holder(flow, object) == Holder::Module
            ),
        }
    }

    pub(super) fn add_reader(&mut self, key: Key<'a>) {
        self.readers.insert(key);
    }

    pub(super) fn add_field(&mut self, name: &'a str) {
        self.fields.insert(name);
    }

    pub(super) fn field_reader(&self, name: &str) -> bool {
        self.fields.contains(name)
    }

    pub(super) fn field(&mut self, key: Key<'a>, name: &str, from: Holder<'a>) {
        if from != Holder::Module {
            return;
        }
        if read_name(name) {
            self.readers.insert(key);
        }
        if MODULE_FIELDS.contains(&name) {
            self.modules.insert(key);
        }
    }

    pub(super) fn has_readers(&self) -> bool {
        !self.readers.is_empty() || !self.fields.is_empty()
    }

    pub(super) fn reader_key(&self, key: &Key<'a>) -> bool {
        self.readers.contains(key)
    }

    pub(super) fn reads(&self) -> bool {
        self.proven || self.doubtful || !self.candidates.is_empty()
    }
}
