use oxc_allocator::GetAllocator;
use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_span::{GetSpan, SPAN};
use oxc_str::Ident;
use untwist_core::ast_util::edit::ExprEdits;
use untwist_core::pass::Cx;

use super::chain::{path_of, resolves_to};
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

pub fn rewrite<'a>(program: &mut Program<'a>, runtime: &Runtime, cx: &mut Cx<'a, '_>) -> usize {
    let Some(key) = runtime.usable(Role::Global) else {
        return 0;
    };
    if shadowed(cx.scoping()) {
        return 0;
    }
    let mut sites = Walk::sites(key, runtime, cx.scoping());
    for statement in program
        .body
        .iter()
        .filter(|statement| is_user(statement, runtime))
    {
        sites.visit_statement(statement);
    }
    let spans = std::mem::take(&mut sites.values);
    let mut edits = ExprEdits::new();
    for span in spans {
        edits.insert(
            span,
            Expression::new_identifier(SPAN, Ident::from(GLOBAL), &*cx),
        );
    }
    let alloc = GetAllocator::allocator(&*cx);
    edits.apply(program, alloc, cx.scoping_mut())
}
