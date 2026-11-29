use oxc_allocator::Allocator;
use oxc_ast::ast::*;
use oxc_ast::builder::AstBuilder;
use oxc_ast_visit::{walk_mut, VisitMut};
use oxc_semantic::Scoping;
use oxc_span::GetSpan;
use oxc_str::{Ident, Str};
use oxc_syntax::scope::ScopeFlags;
use rustc_hash::{FxHashMap, FxHashSet};
use untwist_core::ast_util::prop::number_key;
use untwist_core::pass::{Note, NoteKind};
use untwist_core::semantic::build_scoping;
use untwist_core::visit_js::VisitJs;

use crate::browserify::detect::INHERITED_KEYS;
use crate::browserify::notes;
use crate::model::{Bundle, Module, RequireParam};
use crate::runtime::{js_string, synthetic_statements};
use crate::scan::is_free;
use crate::specifier::ModulePaths;

const REQUIRE: &str = "require";
pub(crate) const FALSY_IDS: [&str; 2] = ["", "0"];

enum Mapped {
    Linked(String),
    Missing,
    Falsy,
}

type Specifiers = FxHashMap<String, Mapped>;

fn specifiers(module: &Module<'_>, paths: &ModulePaths) -> Specifiers {
    let from = module.path.as_str();
    let mut specifiers = Specifiers::default();
    for (id, request) in &module.dependencies {
        let mapped = match (FALSY_IDS.contains(&id.as_str()), paths.get(id)) {
            (true, _) => Mapped::Falsy,
            (false, Some(path)) => Mapped::Linked(paths.specifier(from, path)),
            (false, None) => Mapped::Missing,
        };
        specifiers.insert(request.clone(), mapped);
    }
    specifiers
}

fn request_key(argument: &Argument<'_>) -> Option<String> {
    match argument {
        Argument::StringLiteral(literal) => literal.value.as_str().map(str::to_string),
        Argument::NumericLiteral(literal) => Some(number_key(literal.value)),
        _ => None,
    }
}

fn binds(scoping: &Scoping, name: &str) -> bool {
    scoping
        .symbol_ids()
        .any(|symbol| scoping.symbol_name(symbol) == name)
}

struct Requires<'a, 'r> {
    builder: AstBuilder<'a>,
    scoping: &'r Scoping,
    name: &'r str,
    from: &'r str,
    specifiers: &'r Specifiers,
    paths: &'r ModulePaths,
    unmapped: Vec<String>,
    left: Vec<Option<String>>,
}

impl<'a> Requires<'a, '_> {
    fn is_the_bundle_require(&self, callee: &IdentifierReference<'a>) -> bool {
        callee.name == self.name && is_free(Some(self.scoping), callee)
    }

    fn as_module_id(&self, request: &str) -> Option<String> {
        if INHERITED_KEYS.contains(&request) {
            return None;
        }
        let path = self.paths.get(request)?;
        Some(self.paths.specifier(self.from, path))
    }

    fn specifier(&mut self, request: String) -> Option<String> {
        match self.specifiers.get(&request) {
            Some(Mapped::Linked(specifier)) => Some(specifier.clone()),
            Some(Mapped::Missing) => None,
            Some(Mapped::Falsy) => {
                if self.paths.contains_key(&request) {
                    self.unmapped.push(request);
                }
                None
            }
            None => self.as_module_id(&request),
        }
    }

    fn link(&mut self, it: &mut CallExpression<'a>) {
        let Expression::Identifier(callee) = &mut it.callee else {
            return;
        };
        if !self.is_the_bundle_require(callee) {
            return;
        }
        let Some(argument) = it.arguments.first_mut() else {
            self.left.push(None);
            return;
        };
        let request = request_key(argument);
        let Some(specifier) = request.clone().and_then(|request| self.specifier(request)) else {
            self.left.push(request);
            return;
        };
        let span = argument.span();
        let text = Str::from_str_in(&specifier, &self.builder);
        *argument = Argument::from(Expression::new_string_literal(
            span,
            text,
            None,
            &self.builder,
        ));
        callee.name = Ident::from_str_in(REQUIRE, &self.builder);
    }
}

impl<'a> VisitMut<'a> for Requires<'a, '_> {
    fn visit_call_expression(&mut self, it: &mut CallExpression<'a>) {
        self.link(it);
        walk_mut::walk_call_expression(self, it);
    }
}

struct Linked {
    unmapped: Vec<String>,
    unbound: bool,
    left: Vec<Option<String>>,
}

fn link_module<'a>(
    alloc: &'a Allocator,
    module: &mut Module<'a>,
    paths: &ModulePaths,
    name: &str,
) -> Linked {
    let scoping = build_scoping(module.program()).scoping;
    if name != REQUIRE && binds(&scoping, REQUIRE) {
        return Linked {
            unmapped: Vec::new(),
            unbound: true,
            left: Vec::new(),
        };
    }
    let specifiers = specifiers(module, paths);
    let from = module.path.as_str().to_string();
    let mut requires = Requires {
        builder: AstBuilder::new(alloc),
        scoping: &scoping,
        name,
        from: &from,
        specifiers: &specifiers,
        paths,
        unmapped: Vec::new(),
        left: Vec::new(),
    };
    requires.visit_program(module.program_mut());
    let Requires { unmapped, left, .. } = requires;
    let unbound = name != REQUIRE && still_uses(module.program(), name);
    Linked {
        unmapped,
        unbound,
        left,
    }
}

struct NameUse<'n> {
    name: &'n str,
    found: bool,
}

impl<'a> VisitJs<'a> for NameUse<'_> {
    untwist_core::hooks!(visit_identifier_reference);

    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        self.found |= it.name == self.name;
    }
}

struct Uses<'r> {
    name: &'r str,
    dependencies: &'r [(String, String)],
    ids: &'r FxHashSet<String>,
    total: usize,
    linked: usize,
    rebinds: bool,
    mentions_require: bool,
}

impl Uses<'_> {
    fn resolves(&self, request: &str) -> bool {
        match self.dependencies.iter().rfind(|(_, r)| r == request) {
            Some((id, _)) => !FALSY_IDS.contains(&id.as_str()) && self.ids.contains(id),
            None => !INHERITED_KEYS.contains(&request) && self.ids.contains(request),
        }
    }

    fn links(&self, it: &CallExpression<'_>) -> bool {
        let Expression::Identifier(callee) = &it.callee else {
            return false;
        };
        callee.name == self.name
            && it
                .arguments
                .first()
                .and_then(request_key)
                .is_some_and(|request| self.resolves(&request))
    }
}

impl<'a> VisitJs<'a> for Uses<'_> {
    untwist_core::hooks!(
        visit_identifier_reference,
        visit_binding_identifier,
        visit_call_expression
    );

    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        self.total += usize::from(it.name == self.name);
        self.mentions_require |= it.name == REQUIRE;
    }

    fn visit_binding_identifier(&mut self, it: &BindingIdentifier<'a>) {
        self.rebinds |= it.name == self.name || it.name == REQUIRE;
        self.mentions_require |= it.name == REQUIRE;
    }

    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        self.linked += usize::from(self.links(it));
        untwist_core::visit_js::walk_js::walk_call_expression(self, it);
    }
}

pub fn leaves_require_unbound(
    body: &FunctionBody<'_>,
    name: &str,
    dependencies: &[(String, String)],
    ids: &FxHashSet<String>,
) -> bool {
    let mut uses = Uses {
        name,
        dependencies,
        ids,
        total: 0,
        linked: 0,
        rebinds: false,
        mentions_require: false,
    };
    uses.visit_function_body(body);
    uses.mentions_require && (uses.rebinds || uses.total > uses.linked)
}

fn still_uses(program: &Program<'_>, name: &str) -> bool {
    let mut uses = NameUse { name, found: false };
    uses.visit_program(program);
    uses.found
}

#[derive(Default)]
struct Returns {
    found: bool,
}

impl<'a> VisitJs<'a> for Returns {
    untwist_core::hooks!(
        visit_return_statement,
        visit_function,
        visit_arrow_function_expression
    );

    fn visit_return_statement(&mut self, _it: &ReturnStatement<'a>) {
        self.found = true;
    }

    fn visit_function(&mut self, _it: &Function<'a>, _flags: ScopeFlags) {}

    fn visit_arrow_function_expression(&mut self, _it: &ArrowFunctionExpression<'a>) {}
}

fn runs_to_its_end(program: &Program<'_>) -> bool {
    let mut returns = Returns::default();
    returns.visit_program(program);
    !returns.found
}

fn later_entries(bundle: &Bundle<'_>) -> Vec<Option<String>> {
    let later = &bundle.later_entries;
    later
        .iter()
        .enumerate()
        .filter(|(at, id)| id.is_none() || (**id != bundle.entry_id && !later[..*at].contains(id)))
        .map(|(_, id)| id.clone())
        .collect()
}

fn entry_tail(
    bundle: &Bundle<'_>,
    paths: &ModulePaths,
    later: &[Option<String>],
) -> Option<String> {
    let entry = bundle.entry()?;
    let from = entry.path.as_str();
    let scoping = build_scoping(entry.program()).scoping;
    if binds(&scoping, REQUIRE) || !runs_to_its_end(entry.program()) {
        return None;
    }
    later
        .iter()
        .map(|id| {
            let path = paths.get(id.as_deref()?)?;
            Some(format!(
                "require({});\n",
                js_string(&paths.specifier(from, path))
            ))
        })
        .collect()
}

fn run_later_entries<'a>(
    alloc: &'a Allocator,
    bundle: &mut Bundle<'a>,
    paths: &ModulePaths,
) -> Option<Note> {
    let later = later_entries(bundle);
    if later.is_empty() {
        return None;
    }
    let statements =
        entry_tail(bundle, paths, &later).and_then(|text| synthetic_statements(alloc, text));
    let entry = bundle
        .entry_id
        .clone()
        .and_then(|id| bundle.modules.get_mut(&id));
    match (statements, entry) {
        (Some(statements), Some(entry)) => {
            entry.program_mut().body.extend(statements);
            None
        }
        _ => Some(note(notes::later_entries_not_run(later.len()))),
    }
}

fn note(message: String) -> Note {
    Note {
        pass: "unpack",
        kind: NoteKind::Refusal,
        message,
        span: None,
    }
}

pub fn transforms<'a>(alloc: &'a Allocator, bundle: &mut Bundle<'a>) -> Vec<Note> {
    let paths = ModulePaths::of(bundle);
    let fresh: FxHashMap<String, String> = std::mem::take(&mut bundle.fresh_requires)
        .into_iter()
        .collect();
    let mut unmapped: Vec<(String, String)> = Vec::new();
    let mut unbound: Vec<String> = Vec::new();
    let mut left: Vec<(String, Option<String>)> = Vec::new();
    let takes_the_bundle_require =
        |module: &Module<'a>| module.runtime_require != RequireParam::Absent;
    for (id, module) in bundle.modules.iter_mut() {
        if !takes_the_bundle_require(module) {
            continue;
        }
        let name = fresh.get(id).map_or(REQUIRE, String::as_str);
        let linked = link_module(alloc, module, &paths, name);
        unmapped.extend(
            linked
                .unmapped
                .into_iter()
                .map(|request| (id.clone(), request)),
        );
        if linked.unbound {
            unbound.push(id.clone());
        }
        left.extend(linked.left.into_iter().map(|request| (id.clone(), request)));
    }
    bundle.left_requests = left;
    let unmapped_note = unmapped
        .first()
        .map(|(id, request)| note(notes::unmapped_module_id(id, request, unmapped.len())));
    let unbound_note = unbound
        .first()
        .map(|id| note(notes::require_left_unbound(id, unbound.len())));
    unmapped_note
        .into_iter()
        .chain(unbound_note)
        .chain(run_later_entries(alloc, bundle, &paths))
        .collect()
}
