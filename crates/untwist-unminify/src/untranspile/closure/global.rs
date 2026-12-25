use oxc_allocator::{CloneIn, GetAllocator};
use oxc_ast::ast::*;
use oxc_ast::builder::AstBuilder;
use oxc_ast_visit::{walk_mut, VisitMut};
use oxc_semantic::Scoping;
use oxc_span::{GetSpan, Span, SPAN};
use oxc_str::Ident;
use rustc_hash::FxHashSet;
use untwist_core::ast_util::edit::ExprEdits;
use untwist_core::pass::Cx;
use untwist_core::semantic::{is_foreign_global, keyed_by_another_input};

use super::chain::{path_of, resolves_to};
use super::global_reads;
use super::runtime::{Key, Role, Runtime};
use super::walk::Walk;

pub const GLOBAL: &str = "globalThis";

pub fn is_site(
    expression: &Expression<'_>,
    key: &Key,
    runtime: &Runtime,
    scoping: &Scoping,
) -> bool {
    match (key, runtime.namespace) {
        (Key::Path(path), Some(root)) => {
            path_of(expression, root, scoping).is_some_and(|found| found == *path)
        }
        (Key::Symbol(symbol), None) => matches!(expression.without_parentheses(),
            Expression::Identifier(id) if resolves_to(id, *symbol, scoping)),
        _ => false,
    }
}

pub fn user_statement(statement: &Statement<'_>, at: usize, runtime: &Runtime) -> bool {
    if runtime.is_runtime_at(at) {
        return false;
    }
    at >= runtime.opaque_at || matches!(statement, Statement::FunctionDeclaration(_))
}

pub fn is_user(statement: &Statement<'_>, runtime: &Runtime) -> bool {
    runtime.user.contains(&statement.span())
}

fn shadowed(scoping: &Scoping) -> bool {
    scoping.symbol_names().any(|name| name == GLOBAL)
}

fn written_by_name(scoping: &Scoping) -> bool {
    scoping
        .root_unresolved_references()
        .iter()
        .filter(|(name, _)| name.as_str() == GLOBAL)
        .flat_map(|(_, references)| references)
        .any(|reference| scoping.get_reference(*reference).is_write())
}

pub fn still_named(program: &Program<'_>, runtime: &Runtime, scoping: &Scoping) -> bool {
    let recognised = runtime.trusted_spans().into_iter().collect();
    !written_by_name(scoping)
        && !is_foreign_global(GLOBAL)
        && !keyed_by_another_input(GLOBAL)
        && !global_reads::mentions(program, GLOBAL, &recognised)
}

fn site_spans(program: &Program<'_>, runtime: &Runtime, scoping: &Scoping) -> Vec<Span> {
    let Some(key) = runtime.usable(Role::Global) else {
        return Vec::new();
    };
    if shadowed(scoping) {
        return Vec::new();
    }
    let mut sites = Walk::sites(key, runtime, scoping);
    for statement in program
        .body
        .iter()
        .filter(|statement| is_user(statement, runtime))
    {
        sites.visit_statement(statement);
    }
    std::mem::take(&mut sites.values)
}

struct Renamer<'a> {
    spans: FxHashSet<Span>,
    builder: AstBuilder<'a>,
    name: Ident<'a>,
}

impl<'a> VisitMut<'a> for Renamer<'a> {
    fn visit_expression(&mut self, it: &mut Expression<'a>) {
        if self.spans.contains(&it.span()) {
            *it = Expression::new_identifier(SPAN, self.name, &self.builder);
            return;
        }
        walk_mut::walk_expression(self, it);
    }
}

pub fn rewritten_copy<'a>(
    program: &Program<'a>,
    runtime: &Runtime,
    cx: &Cx<'a, '_>,
) -> Option<Program<'a>> {
    let spans: FxHashSet<Span> = site_spans(program, runtime, cx.scoping())
        .into_iter()
        .collect();
    if spans.is_empty() {
        return None;
    }
    let alloc = GetAllocator::allocator(cx);
    let mut copy = program.clone_in_with_semantic_ids(alloc);
    let mut renamer = Renamer {
        spans,
        builder: AstBuilder::new(alloc),
        name: Ident::from(GLOBAL),
    };
    renamer.visit_program(&mut copy);
    Some(copy)
}

pub fn rewrite<'a>(program: &mut Program<'a>, runtime: &Runtime, cx: &mut Cx<'a, '_>) -> usize {
    let mut edits = ExprEdits::new();
    for span in site_spans(program, runtime, cx.scoping()) {
        edits.insert(
            span,
            Expression::new_identifier(SPAN, Ident::from(GLOBAL), &*cx),
        );
    }
    let alloc = GetAllocator::allocator(&*cx);
    edits.apply(program, alloc, cx.scoping_mut())
}
