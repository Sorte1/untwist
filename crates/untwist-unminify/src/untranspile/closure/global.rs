use oxc_ast::ast::*;
use oxc_ast_visit::{walk_mut, VisitMut};
use oxc_semantic::Scoping;
use oxc_span::GetSpan;
use oxc_str::Ident;
use untwist_core::pass::Cx;

use super::chain::{path_of, resolves_to};
use super::runtime::{Key, Role, Runtime};

const GLOBAL: &str = "globalThis";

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

struct Sites<'r, 'c, 'a, 'x> {
    key: &'r Key,
    runtime: &'r Runtime,
    scoping: &'c Scoping,
    cx: &'c Cx<'a, 'x>,
    count: usize,
}

impl<'a> VisitMut<'a> for Sites<'_, '_, 'a, '_> {
    fn visit_expression(&mut self, it: &mut Expression<'a>) {
        if is_site(it, self.key, self.runtime, self.scoping) {
            *it = Expression::new_identifier(it.span(), Ident::from(GLOBAL), self.cx);
            self.count += 1;
            return;
        }
        walk_mut::walk_expression(self, it);
    }
}

fn shadowed(scoping: &Scoping) -> bool {
    scoping.symbol_names().any(|name| name == GLOBAL)
}

pub fn rewrite<'a>(program: &mut Program<'a>, runtime: &Runtime, cx: &Cx<'a, '_>) -> usize {
    let scoping = cx.scoping();
    let Some(key) = runtime.usable(Role::Global) else {
        return 0;
    };
    if shadowed(scoping) {
        return 0;
    }
    let mut sites = Sites {
        key,
        runtime,
        scoping,
        cx,
        count: 0,
    };
    for statement in program.body.iter_mut() {
        if is_user(statement, runtime) {
            sites.visit_statement(statement);
        }
    }
    sites.count
}
