use oxc_allocator::Vec as AVec;
use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_span::{GetSpan, Span};
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};
use untwist_core::pass::Cx;
use untwist_core::semantic::is_shared_global;

use super::runtime::{Key, Runtime};
use super::walk::Walk;

const OWN_PREFIX: &str = "$jscomp$";

pub fn declarator_symbol(declarator: &VariableDeclarator<'_>) -> Option<SymbolId> {
    match &declarator.id {
        BindingPattern::BindingIdentifier(id) => id.symbol_id.get(),
        _ => None,
    }
}

pub fn own_helper(statement: &Statement<'_>, scoping: &Scoping) -> bool {
    let Statement::VariableDeclaration(declaration) = statement else {
        return false;
    };
    declaration.declarations.iter().all(|declarator| {
        let unread = declarator_symbol(declarator)
            .is_some_and(|symbol| scoping.get_resolved_reference_ids(symbol).is_empty());
        let named = matches!(&declarator.id, BindingPattern::BindingIdentifier(id)
            if id.name.as_str().starts_with(OWN_PREFIX));
        let function = declarator
            .init
            .as_ref()
            .is_some_and(super::namespace::is_function);
        unread && named && function
    })
}

fn trusted<'r>(runtime: &'r Runtime) -> impl Iterator<Item = (usize, &'r Key)> + 'r {
    runtime
        .definitions
        .iter()
        .enumerate()
        .filter(|(_, definition)| runtime.trusted(definition))
        .map(|(index, definition)| (index, &definition.key))
}

struct Index<'r> {
    runtime: &'r Runtime,
    by_key: FxHashMap<&'r Key, Vec<usize>>,
    path_spans: FxHashMap<Span, Vec<usize>>,
    paths: Vec<&'r str>,
}

impl<'r> Index<'r> {
    fn new(runtime: &'r Runtime) -> Self {
        let mut by_key: FxHashMap<&Key, Vec<usize>> = FxHashMap::default();
        for (index, definition) in runtime.definitions.iter().enumerate() {
            by_key.entry(&definition.key).or_default().push(index);
        }
        let mut path_spans: FxHashMap<Span, Vec<usize>> = FxHashMap::default();
        let mut paths = Vec::new();
        for (index, key) in trusted(runtime) {
            if let Key::Path(path) = key {
                path_spans
                    .entry(runtime.definitions[index].span)
                    .or_default()
                    .push(index);
                paths.push(path.as_str());
            }
        }
        paths.sort_unstable();
        paths.dedup();
        Self {
            runtime,
            by_key,
            path_spans,
            paths,
        }
    }

    fn trusted_at(&self, key: &Key) -> impl Iterator<Item = usize> + '_ {
        self.by_key
            .get(key)
            .into_iter()
            .flatten()
            .copied()
            .filter(|index| self.runtime.trusted(&self.runtime.definitions[*index]))
    }

    fn trusted_key(&self, key: &Key) -> bool {
        self.trusted_at(key).next().is_some()
    }

    fn trusted_span(&self, span: Span) -> bool {
        self.path_spans.contains_key(&span)
    }

    fn trusted_symbol(&self, symbol: SymbolId) -> bool {
        self.trusted_key(&Key::Symbol(symbol))
    }

    fn members(&self, key: &Key) -> Vec<Key> {
        let Key::Path(parent) = key else {
            return Vec::new();
        };
        let prefix = format!("{parent}.");
        let from = self.paths.partition_point(|path| *path < prefix.as_str());
        self.paths[from..]
            .iter()
            .take_while(|path| path.starts_with(prefix.as_str()))
            .map(|path| Key::Path((*path).to_string()))
            .collect()
    }

    fn dead(&self, live: &Live, wanted: &Key) -> bool {
        self.trusted_at(wanted).any(|index| !live.contains(&index))
    }

    fn dead_span(&self, live: &Live, span: Span) -> bool {
        self.path_spans
            .get(&span)
            .is_some_and(|indices| indices.iter().any(|index| !live.contains(index)))
    }
}

struct Reads {
    keys: Vec<Key>,
    namespace: bool,
}

fn kept_reads(
    program: &Program<'_>,
    index: &Index<'_>,
    removed: &FxHashSet<oxc_span::Span>,
    scoping: &Scoping,
) -> Reads {
    let runtime = index.runtime;
    let mut reads = Reads {
        keys: Vec::new(),
        namespace: false,
    };
    let mut symbols = Walk::symbols(scoping).skipping(removed);
    for statement in &program.body {
        let dropped = runtime.namespace.is_some() && own_helper(statement, scoping);
        if index.trusted_span(statement.span()) || dropped {
            continue;
        }
        if let Some(root) = runtime.namespace {
            if is_namespace(statement, root) {
                continue;
            }
            let mut uses = Walk::uses(root, scoping).skipping(removed);
            uses.visit_statement(statement);
            reads.namespace |= uses.counted > 0;
            reads
                .keys
                .extend(uses.reads.iter().map(|read| runtime.resolve_path(read)));
            reads.keys.extend(
                uses.writes
                    .iter()
                    .filter_map(|write| write.rsplit_once('.'))
                    .map(|(parent, _)| runtime.resolve_path(parent)),
            );
        }
        visit_kept(statement, index, &mut symbols);
    }
    reads
        .keys
        .extend(symbols.found.into_iter().map(Key::Symbol));
    reads.keys.extend(shared_keys(runtime, scoping));
    reads.namespace |= runtime
        .namespace
        .is_some_and(|root| is_shared_global(scoping.symbol_name(root)));
    reads
}

fn shared_keys(runtime: &Runtime, scoping: &Scoping) -> Vec<Key> {
    let namespace_shared = runtime
        .namespace
        .is_some_and(|root| is_shared_global(scoping.symbol_name(root)));
    trusted(runtime)
        .filter(|(_, key)| match key {
            Key::Symbol(symbol) => is_shared_global(scoping.symbol_name(*symbol)),
            Key::Path(_) => namespace_shared,
        })
        .map(|(_, key)| key.clone())
        .collect()
}

fn visit_kept<'a>(statement: &Statement<'a>, index: &Index<'_>, symbols: &mut Walk<'_, '_>) {
    match statement {
        Statement::FunctionDeclaration(function)
            if function
                .id
                .as_ref()
                .and_then(|id| id.symbol_id.get())
                .is_some_and(|symbol| index.trusted_symbol(symbol)) => {}
        Statement::VariableDeclaration(declaration) => {
            for declarator in &declaration.declarations {
                let swept = declarator_symbol(declarator)
                    .is_some_and(|symbol| index.trusted_symbol(symbol));
                if !swept {
                    symbols.visit_variable_declarator(declarator);
                }
            }
        }
        other => symbols.visit_statement(other),
    }
}

fn is_namespace(statement: &Statement<'_>, root: SymbolId) -> bool {
    matches!(statement, Statement::VariableDeclaration(declaration)
        if declaration.declarations.iter().any(|declarator| declarator_symbol(declarator) == Some(root)))
}

struct Live(Vec<bool>);

impl Live {
    fn insert(&mut self, index: usize) -> bool {
        match self.0.get_mut(index) {
            Some(seen) if !*seen => {
                *seen = true;
                true
            }
            _ => false,
        }
    }

    fn contains(&self, index: &usize) -> bool {
        self.0.get(*index).copied().unwrap_or(false)
    }
}

fn live(index: &Index<'_>, reads: Vec<Key>) -> Live {
    let definitions = &index.runtime.definitions;
    let mut live = Live(vec![false; definitions.len()]);
    let mut queue = reads;
    while let Some(key) = queue.pop() {
        if !index.trusted_key(&key) {
            continue;
        }
        let indices = index.by_key.get(&key).cloned().unwrap_or_default();
        for at in indices {
            if live.insert(at) {
                queue.extend(definitions[at].deps.iter().cloned());
                queue.extend(index.members(&key));
            }
        }
    }
    live
}

fn keep_declarators(
    declaration: &mut VariableDeclaration<'_>,
    index: &Index<'_>,
    live: &Live,
) -> usize {
    let before = declaration.declarations.len();
    declaration.declarations.retain(|declarator| {
        !declarator_symbol(declarator).is_some_and(|symbol| index.dead(live, &Key::Symbol(symbol)))
    });
    before - declaration.declarations.len()
}

pub fn sweep<'a>(
    program: &mut Program<'a>,
    runtime: &Runtime,
    removed: &FxHashSet<oxc_span::Span>,
    cx: &mut Cx<'a, '_>,
) -> usize {
    if trusted(runtime).next().is_none() {
        return 0;
    }
    let scoping = cx.scoping();
    let index = Index::new(runtime);
    let reads = kept_reads(program, &index, removed, scoping);
    let namespace_needed = reads.namespace;
    let live = live(&index, reads.keys);
    let paths_left =
        trusted(runtime).any(|(index, key)| live.contains(&index) && matches!(key, Key::Path(_)));
    let untrusted_paths = runtime
        .definitions
        .iter()
        .any(|definition| matches!(definition.key, Key::Path(_)) && !runtime.trusted(definition));
    let drop_namespace =
        runtime.namespace.is_some() && !namespace_needed && !paths_left && !untrusted_paths;
    let own: Vec<bool> = program
        .body
        .iter()
        .map(|statement| own_helper(statement, scoping))
        .collect();
    let old = std::mem::replace(&mut program.body, AVec::new_in(&*cx));
    let mut swept = 0;
    for (mut statement, own) in old.into_iter().zip(own) {
        let namespace = runtime
            .namespace
            .is_some_and(|root| is_namespace(&statement, root));
        let gone = index.dead_span(&live, statement.span())
            || (runtime.namespace.is_some() && own)
            || (namespace && drop_namespace)
            || swept_function(&statement, &index, &live);
        if gone {
            swept += 1;
            continue;
        }
        if let Statement::VariableDeclaration(declaration) = &mut statement {
            swept += keep_declarators(declaration, &index, &live);
            if declaration.declarations.is_empty() {
                continue;
            }
        }
        program.body.push(statement);
    }
    swept
}

fn swept_function(statement: &Statement<'_>, index: &Index<'_>, live: &Live) -> bool {
    matches!(statement, Statement::FunctionDeclaration(function)
        if function.id.as_ref().and_then(|id| id.symbol_id.get())
            .is_some_and(|symbol| index.dead(live, &Key::Symbol(symbol))))
}
