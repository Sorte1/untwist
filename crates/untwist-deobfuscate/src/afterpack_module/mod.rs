mod chain;
mod find;
mod late;
mod rewrite;

pub(crate) use chain::copied_value;
pub(crate) use find::builtin_request;
pub(crate) use late::Late;

use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::FxHashSet;

use crate::bindings::resolved_symbol;
use untwist_core::pass::{Cx, Interest, Pass};
use untwist_core::semantic::scope_hazard;

fn declared_names(declaration: &Declaration<'_>, found: &mut FxHashSet<SymbolId>) {
    let ids: Vec<&BindingIdentifier<'_>> = match declaration {
        Declaration::VariableDeclaration(declaration) => declaration
            .declarations
            .iter()
            .flat_map(|declarator| declarator.id.get_binding_identifiers())
            .collect(),
        Declaration::FunctionDeclaration(function) => function.id.iter().collect(),
        Declaration::ClassDeclaration(class) => class.id.iter().collect(),
        _ => Vec::new(),
    };
    found.extend(ids.into_iter().filter_map(|id| id.symbol_id.get()));
}

pub(crate) fn exported_symbols(program: &Program<'_>, scoping: &Scoping) -> FxHashSet<SymbolId> {
    let mut found = FxHashSet::default();
    for statement in &program.body {
        match statement {
            Statement::ExportNamedDeclaration(export) => {
                found.extend(export.specifiers.iter().filter_map(
                    |specifier| match &specifier.local {
                        ModuleExportName::IdentifierReference(id) => resolved_symbol(id, scoping),
                        _ => None,
                    },
                ));
            }
            Statement::ExportDeclaration(export) => declared_names(&export.declaration, &mut found),
            _ => {}
        }
    }
    found
}

pub const PASS: &str = "inline-afterpack-module-init";

#[derive(Default)]
pub struct InlineAfterpackModuleInit {
    settled: bool,
}

pub fn boxed<'a>() -> Box<dyn Pass<'a> + 'a> {
    Box::new(InlineAfterpackModuleInit::default())
}

impl<'a> Pass<'a> for InlineAfterpackModuleInit {
    fn name(&self) -> &'static str {
        PASS
    }

    fn interest(&self) -> Interest {
        Interest::ENTER_PROGRAM
    }

    fn enter_program(&mut self, program: &mut Program<'a>, cx: &mut Cx<'a, '_>) {
        if self.settled || !cx.is_program_unchanged_this_traversal() {
            return;
        }
        self.settled = true;
        if scope_hazard(cx.scoping()).is_some() {
            return;
        }
        let Some(init) = find::find(program, cx.scoping()) else {
            return;
        };
        let changes = rewrite::inline(program, cx, &init);
        cx.changed_by(changes);
        *cx.scoping_mut() = untwist_core::semantic::build_scoping(program).scoping;
        cx.binding_moved();
    }
}
