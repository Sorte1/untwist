use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};
use untwist_core::host_globals::NODE_BUILTIN_MODULES;

use super::early::{Seen, Unit};
use super::for_of::unlabelled;
use super::identify::{self, Definition};
use super::shapes::Kind;

const NODE_SCHEME: &str = "node:";

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Root {
    Function,
    Module,
    CommonJs,
    Script,
    SharedScript,
}

#[derive(Clone, Copy)]
pub struct Start {
    pub statement: usize,
    pub declarator: usize,
}

struct Candidate<'k> {
    symbol: SymbolId,
    at: (usize, usize),
    shared: Option<&'k str>,
    is_alias: bool,
}

type Hoisted<'k, 'a> = FxHashMap<SymbolId, Vec<&'k Function<'a>>>;

pub fn settled(
    statements: &[Statement<'_>],
    start: Start,
    root: Root,
    (scoping, shared): (&Scoping, bool),
) -> Vec<SymbolId> {
    if root == Root::SharedScript {
        return Vec::new();
    }
    let candidates = candidates(statements, start, scoping, shared);
    if candidates.iter().all(|candidate| candidate.is_alias) {
        return Vec::new();
    }
    let keeps_words = root == Root::Script
        || (root != Root::Module
            && candidates
                .iter()
                .any(|candidate| candidate.shared.is_some()));
    let mut front = Front::new(statements, root, scoping, keeps_words);
    candidates
        .into_iter()
        .filter(|candidate| {
            front.run_to(statements, candidate.at);
            front.cannot_reach(candidate)
        })
        .map(|candidate| candidate.symbol)
        .collect()
}

pub fn called_by_importers(
    statements: &[Statement<'_>],
    scoping: &Scoping,
) -> Option<FxHashSet<SymbolId>> {
    if !asks_other_files(statements) {
        return Some(FxHashSet::default());
    }
    let mut front = Front::new(statements, Root::Module, scoping, false);
    front.reach_exports(statements);
    (!front.seen.unresolved).then_some(front.reached)
}

fn candidates<'k>(
    statements: &'k [Statement<'_>],
    start: Start,
    scoping: &Scoping,
    shared: bool,
) -> Vec<Candidate<'k>> {
    let mut found = Vec::new();
    for (index, statement) in statements.iter().enumerate().skip(start.statement) {
        let Statement::VariableDeclaration(declaration) = statement else {
            continue;
        };
        let first = if index == start.statement {
            start.declarator
        } else {
            0
        };
        for (position, declarator) in declaration.declarations.iter().enumerate().skip(first) {
            if !identify::may_declare_helper(declarator) {
                continue;
            }
            let BindingPattern::BindingIdentifier(id) = &declarator.id else {
                continue;
            };
            let Some((symbol, helper)) = identify::declarator(declarator, scoping, shared) else {
                continue;
            };
            found.push(Candidate {
                symbol,
                at: (index, position),
                shared: (helper.definition == Definition::Shared).then(|| id.name.as_str()),
                is_alias: matches!(helper.kind, Kind::Alias(_)),
            });
        }
    }
    found
}

fn declared_function<'k, 'a>(statement: &'k Statement<'a>) -> Option<&'k Function<'a>> {
    match unlabelled(statement) {
        Statement::FunctionDeclaration(function) => Some(function),
        Statement::ExportDeclaration(export) => match &export.declaration {
            Declaration::FunctionDeclaration(function) => Some(function),
            _ => None,
        },
        Statement::ExportDefaultDeclaration(export) => match &export.declaration {
            ExportDefaultDeclarationKind::FunctionDeclaration(function) => Some(function),
            _ => None,
        },
        _ => None,
    }
}

fn symbol_of(function: &Function<'_>) -> Option<SymbolId> {
    function.id.as_ref()?.symbol_id.get()
}

fn hoisted<'k, 'a>(statements: &'k [Statement<'a>]) -> Hoisted<'k, 'a> {
    let mut hoisted = Hoisted::default();
    for function in statements.iter().filter_map(declared_function) {
        if let Some(symbol) = symbol_of(function) {
            hoisted.entry(symbol).or_default().push(function);
        }
    }
    hoisted
}

fn callers(
    hoisted: &Hoisted<'_, '_>,
    root: Root,
    scoping: &Scoping,
) -> FxHashMap<SymbolId, Vec<SymbolId>> {
    let mut callers: FxHashMap<SymbolId, Vec<SymbolId>> = FxHashMap::default();
    if root != Root::Script {
        return callers;
    }
    for (caller, functions) in hoisted {
        let mut seen = Seen::default();
        for function in functions {
            seen.walk(Unit::Function(function), scoping);
        }
        for named in seen.symbols {
            callers.entry(named).or_default().push(*caller);
        }
    }
    callers
}

fn is_builtin(request: &str) -> bool {
    request.starts_with(NODE_SCHEME) || NODE_BUILTIN_MODULES.contains(&request)
}

fn asks_other_files(statements: &[Statement<'_>]) -> bool {
    statements.iter().any(|statement| {
        let source = match statement {
            Statement::ImportDeclaration(import) => Some(&import.source),
            Statement::ExportAllDeclaration(export) => Some(&export.source),
            Statement::ExportFromDeclaration(export) => Some(&export.source),
            _ => None,
        };
        source.is_some_and(|source| !source.value.as_str().is_some_and(is_builtin))
    })
}

struct Front<'k, 'a, 's> {
    scoping: &'s Scoping,
    root: Root,
    callers: FxHashMap<SymbolId, Vec<SymbolId>>,
    hoisted: Hoisted<'k, 'a>,
    seen: Seen<'a>,
    reached: FxHashSet<SymbolId>,
    waiting: Vec<SymbolId>,
    at: (usize, usize),
}

impl<'k, 'a, 's> Front<'k, 'a, 's> {
    fn new(
        statements: &'k [Statement<'a>],
        root: Root,
        scoping: &'s Scoping,
        keeps_words: bool,
    ) -> Self {
        let hoisted = hoisted(statements);
        Self {
            scoping,
            root,
            callers: callers(&hoisted, root, scoping),
            hoisted,
            seen: Seen::with_words(keeps_words),
            reached: FxHashSet::default(),
            waiting: Vec::new(),
            at: (0, 0),
        }
    }

    fn reach_exports(&mut self, statements: &'k [Statement<'a>]) {
        for statement in statements {
            match statement {
                Statement::ExportNamedDeclaration(export) => {
                    for specifier in &export.specifiers {
                        if let ModuleExportName::IdentifierReference(local) = &specifier.local {
                            self.seen.name(local, self.scoping);
                        }
                    }
                }
                Statement::ExportDeclaration(_) | Statement::ExportDefaultDeclaration(_) => {
                    if let Some(function) = declared_function(statement) {
                        self.walk(Unit::Function(function));
                    }
                }
                _ => {}
            }
        }
        self.follow();
    }

    fn walk(&mut self, unit: Unit<'k, 'a>) {
        self.seen.walk(unit, self.scoping);
    }

    fn follow(&mut self) {
        loop {
            self.waiting.extend(self.seen.symbols.drain());
            let Some(symbol) = self.waiting.pop() else {
                return;
            };
            if !self.reached.insert(symbol) {
                continue;
            }
            for function in self.hoisted.get(&symbol).cloned().unwrap_or_default() {
                self.walk(Unit::Function(function));
            }
        }
    }

    fn run_statement(&mut self, statement: &'k Statement<'a>, from: usize) {
        match statement {
            Statement::VariableDeclaration(declaration) => {
                for declarator in declaration.declarations.iter().skip(from) {
                    self.walk(Unit::Declarator(declarator));
                }
            }
            Statement::ImportDeclaration(_)
            | Statement::ExportAllDeclaration(_)
            | Statement::ExportFromDeclaration(_)
            | Statement::ExportNamedDeclaration(_) => {}
            _ if declared_function(statement).is_some() => {}
            _ => self.walk(Unit::Statement(statement)),
        }
    }

    fn run_to(&mut self, statements: &'k [Statement<'a>], (index, position): (usize, usize)) {
        while self.at.0 < index {
            self.run_statement(&statements[self.at.0], self.at.1);
            self.at = (self.at.0 + 1, 0);
        }
        if let Statement::VariableDeclaration(declaration) = &statements[index] {
            for declarator in &declaration.declarations[self.at.1..position] {
                self.walk(Unit::Declarator(declarator));
            }
        }
        self.at = (index, position);
        self.follow();
        while self.reach_spelled() {
            self.follow();
        }
    }

    fn reach_spelled(&mut self) -> bool {
        if self.root != Root::Script {
            return false;
        }
        let spelled = self.hoisted.keys().copied().filter(|symbol| {
            !self.reached.contains(symbol)
                && self.seen.words.contains(self.scoping.symbol_name(*symbol))
        });
        self.waiting.extend(spelled);
        !self.waiting.is_empty()
    }

    fn cannot_reach(&self, candidate: &Candidate<'_>) -> bool {
        !self.seen.unresolved
            && !self.reached.contains(&candidate.symbol)
            && self.this_holds_no(candidate.shared)
            && self.no_script_reaches(candidate.symbol)
    }

    fn this_holds_no(&self, shared: Option<&str>) -> bool {
        let Some(name) = shared.filter(|_| self.root != Root::Module) else {
            return true;
        };
        !self.seen.exports_escape && !self.seen.global_escapes && !self.seen.words.contains(name)
    }

    fn no_script_reaches(&self, symbol: SymbolId) -> bool {
        if self.root != Root::Script {
            return true;
        }
        let exposed = self.hoisted_reaching(symbol);
        exposed.is_empty()
            || (!self.seen.global_escapes
                && !self.seen.this_escapes
                && !exposed.iter().any(|name| self.seen.words.contains(name)))
    }

    fn hoisted_reaching(&self, symbol: SymbolId) -> Vec<&str> {
        let mut found: FxHashSet<SymbolId> = FxHashSet::default();
        let mut waiting = vec![symbol];
        while let Some(named) = waiting.pop() {
            for caller in self.callers.get(&named).into_iter().flatten() {
                if found.insert(*caller) {
                    waiting.push(*caller);
                }
            }
        }
        found
            .into_iter()
            .map(|caller| self.scoping.symbol_name(caller))
            .collect()
    }
}
