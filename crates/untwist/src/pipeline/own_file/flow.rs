use std::collections::{HashMap, HashSet};

use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_syntax::symbol::SymbolId;
use untwist_core::visit_js::VisitJs;

use super::argv::Uses;
use super::find::Find;
use super::modules::plain_callee;
use super::paths::{callee_name, Paths};
use super::process::Escapes;
use super::scan::{Mode, Scan};
use super::{runs_its_own_text, COMMANDS, COPIES, FORWARDS, PATH_READS};

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Key<'a> {
    Name(&'a str),
    Symbol(SymbolId),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Source {
    Content,
    Sealed,
}

#[derive(Clone, Copy)]
pub(super) enum Reader<'a> {
    Binding(Key<'a>),
    Property(&'a str),
}

const URL_READ: &str = "fetch";

pub(super) type Params<'a> = HashSet<Key<'a>>;

fn forwarded(callee: &Expression<'_>) -> Option<Source> {
    let Expression::StaticMemberExpression(member) = callee.without_parentheses() else {
        return None;
    };
    let name = callee_name(&member.object)?;
    if PATH_READS.contains(&name) {
        return Some(Source::Content);
    }
    COPIES.contains(&name).then_some(Source::Sealed)
}

pub(super) struct Flow<'a, 's> {
    scoping: Option<&'s Scoping>,
    pub(super) own: HashSet<Key<'a>>,
    pub(super) hosts: HashSet<Key<'a>>,
    pub(super) argvs: HashSet<Key<'a>>,
    pub(super) properties: HashSet<&'a str>,
    pub(super) readers: HashSet<Key<'a>>,
    pub(super) reader_properties: HashSet<&'a str>,
    pub(super) content: HashSet<Key<'a>>,
    pub(super) named: HashSet<Key<'a>>,
    pub(super) aliases: HashMap<Key<'a>, &'static str>,
    pub(super) commonjs: bool,
}

impl<'a, 's> Flow<'a, 's> {
    pub(super) fn new(scoping: Option<&'s Scoping>) -> Self {
        Self {
            scoping,
            own: HashSet::new(),
            hosts: HashSet::new(),
            argvs: HashSet::new(),
            properties: HashSet::new(),
            readers: HashSet::new(),
            reader_properties: HashSet::new(),
            content: HashSet::new(),
            named: HashSet::new(),
            aliases: HashMap::new(),
            commonjs: false,
        }
    }

    pub(super) fn size(&self) -> usize {
        self.own.len()
            + self.hosts.len()
            + self.argvs.len()
            + self.properties.len()
            + self.readers.len()
            + self.reader_properties.len()
            + self.content.len()
            + self.named.len()
            + self.aliases.len()
    }

    pub(super) fn absorb(&mut self, other: Flow<'a, '_>) {
        self.own.extend(other.own);
        self.hosts.extend(other.hosts);
        self.argvs.extend(other.argvs);
        self.properties.extend(other.properties);
        self.readers.extend(other.readers);
        self.reader_properties.extend(other.reader_properties);
        self.content.extend(other.content);
        self.named.extend(other.named);
        self.aliases.extend(other.aliases);
    }

    pub(super) fn scoped(&self) -> bool {
        self.scoping.is_some()
    }

    pub(super) fn bound(&self, id: &BindingIdentifier<'a>) -> Key<'a> {
        match (self.scoping, id.symbol_id.get()) {
            (Some(_), Some(symbol)) => Key::Symbol(symbol),
            _ => Key::Name(id.name.as_str()),
        }
    }

    pub(super) fn read(&self, id: &IdentifierReference<'a>) -> Key<'a> {
        let symbol = self
            .scoping
            .zip(id.reference_id.get())
            .and_then(|(scoping, reference)| scoping.get_reference(reference).symbol_id());
        match symbol {
            Some(symbol) => Key::Symbol(symbol),
            None => Key::Name(id.name.as_str()),
        }
    }

    fn reader(&self, callee: &Expression<'a>) -> bool {
        match callee.without_parentheses() {
            Expression::Identifier(id) => self.readers.contains(&self.read(id)),
            other => callee_name(other).is_some_and(|name| self.reader_properties.contains(name)),
        }
    }

    pub(super) fn runs_its_own_text<'k>(
        &self,
        call: &'k CallExpression<'a>,
    ) -> Option<&'k CallExpression<'a>> {
        match self.commonjs {
            true => None,
            false => runs_its_own_text(call),
        }
    }

    pub(super) fn has_reader(&self, reader: Reader<'a>) -> bool {
        match reader {
            Reader::Binding(key) => self.readers.contains(&key),
            Reader::Property(name) => self.reader_properties.contains(name),
        }
    }

    pub(super) fn source(
        &self,
        call: &CallExpression<'a>,
        params: Option<&Params<'a>>,
    ) -> Option<Source> {
        let name = callee_name(&call.callee)?;
        if name != URL_READ && plain_callee(self, &call.callee) {
            return None;
        }
        let paths = Paths::new(self, params);
        let at = |index: usize| {
            call.arguments
                .get(index)
                .and_then(Argument::as_expression)
                .is_some_and(|path| paths.own(path))
        };
        if PATH_READS.contains(&name) && at(0) {
            return Some(Source::Content);
        }
        if COPIES.contains(&name) && at(0) {
            return Some(Source::Sealed);
        }
        if FORWARDS.contains(&name) && at(1) {
            if let Some(source) = forwarded(&call.callee) {
                return Some(source);
            }
        }
        if COMMANDS.contains(&name)
            && paths.mentioned(&call.arguments)
            && !paths.reruns_itself(name, &call.arguments)
        {
            return Some(Source::Sealed);
        }
        let reader = self.reader(&call.callee)
            && call
                .arguments
                .iter()
                .filter_map(Argument::as_expression)
                .any(|argument| paths.own(argument));
        reader.then_some(Source::Sealed)
    }

    pub(super) fn carries(&self, expression: &Expression<'a>) -> bool {
        let mut scan = Scan::new(self, Mode::Carries);
        scan.visit_expression(expression);
        scan.found
    }

    pub(super) fn param_keys(&self, params: &FormalParameters<'a>) -> Vec<Key<'a>> {
        let rest = params.rest.iter().map(|rest| &rest.rest.argument);
        params
            .items
            .iter()
            .map(|param| &param.pattern)
            .chain(rest)
            .flat_map(|pattern| pattern.get_binding_identifiers())
            .map(|id| self.bound(id))
            .collect()
    }

    pub(super) fn holds_content(&self, id: &IdentifierReference<'a>) -> bool {
        self.content.contains(&self.read(id))
    }

    pub(super) fn collect(&self, program: &Program<'a>) -> Flow<'a, 's> {
        let mut collect = Scan::new(self, Mode::Collect);
        collect.visit_program(program);
        collect.added
    }

    pub(super) fn uses_argv(&self, program: &Program<'a>) -> bool {
        let mut uses = Uses::new(self);
        uses.visit_program(program);
        uses.found
    }

    pub(super) fn escapes<'k>(
        &'k self,
        program: &Program<'a>,
        fields: bool,
    ) -> Escapes<'k, 'a, 's> {
        let mut escapes = Escapes::new(self, fields);
        escapes.visit_program(program);
        escapes
    }

    pub(super) fn process_escapes(&self, program: &Program<'a>, fields: bool) -> bool {
        self.escapes(program, fields).found()
    }

    pub(super) fn finds(&self, program: &Program<'a>) -> bool {
        let mut find = Find::new(self, false);
        find.visit_program(program);
        find.found
    }

    pub(super) fn glance(&self, program: &Program<'a>, aliases: bool) -> Find<'_, 'a, 's> {
        let mut find = Find::new(self, true);
        find.aliases = aliases;
        find.visit_program(program);
        find
    }
}
