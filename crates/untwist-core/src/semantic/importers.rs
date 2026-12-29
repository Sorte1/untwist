use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_syntax::scope::ScopeFlags;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};

use crate::ast_util::statements::unlabelled;
use crate::host_globals::NODE_BUILTIN_MODULES;
use crate::visit_js::VisitJs;

const NODE_SCHEME: &str = "node:";

pub type HoistedFunctions<'k, 'a> = FxHashMap<SymbolId, Vec<&'k Function<'a>>>;

pub fn declared_function<'k, 'a>(statement: &'k Statement<'a>) -> Option<&'k Function<'a>> {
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

pub fn hoisted_functions<'k, 'a>(statements: &'k [Statement<'a>]) -> HoistedFunctions<'k, 'a> {
    let mut hoisted = HoistedFunctions::default();
    for function in statements.iter().filter_map(declared_function) {
        if let Some(symbol) = function.id.as_ref().and_then(|id| id.symbol_id.get()) {
            hoisted.entry(symbol).or_default().push(function);
        }
    }
    hoisted
}

pub fn called_by_importers(
    statements: &[Statement<'_>],
    scoping: &Scoping,
) -> Option<FxHashSet<SymbolId>> {
    if !asks_other_files(statements) {
        return Some(FxHashSet::default());
    }
    let mut named = Named {
        scoping,
        waiting: Vec::new(),
        unresolved: false,
    };
    named.name_exports(statements);
    let hoisted = hoisted_functions(statements);
    let mut reached = FxHashSet::default();
    while let Some(symbol) = named.waiting.pop() {
        if !reached.insert(symbol) {
            continue;
        }
        for function in hoisted.get(&symbol).into_iter().flatten() {
            named.visit_function(function, ScopeFlags::Function);
        }
    }
    (!named.unresolved).then_some(reached)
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

struct Named<'s> {
    scoping: &'s Scoping,
    waiting: Vec<SymbolId>,
    unresolved: bool,
}

impl Named<'_> {
    fn name_exports(&mut self, statements: &[Statement<'_>]) {
        for statement in statements {
            match statement {
                Statement::ExportNamedDeclaration(export) => {
                    for specifier in &export.specifiers {
                        if let ModuleExportName::IdentifierReference(local) = &specifier.local {
                            self.visit_identifier_reference(local);
                        }
                    }
                }
                Statement::ExportDeclaration(_) | Statement::ExportDefaultDeclaration(_) => {
                    if let Some(function) = declared_function(statement) {
                        self.visit_function(function, ScopeFlags::Function);
                    }
                }
                _ => {}
            }
        }
    }
}

impl<'a> VisitJs<'a> for Named<'_> {
    crate::hooks!(visit_identifier_reference);

    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        let Some(reference) = it.reference_id.get() else {
            self.unresolved = true;
            return;
        };
        self.waiting
            .extend(self.scoping.get_reference(reference).symbol_id());
    }
}

#[cfg(test)]
mod tests {
    use super::called_by_importers;
    use crate::parse::parse_program;
    use crate::semantic::build_scoping;
    use crate::visit_js::VisitJs;
    use oxc_allocator::Allocator;
    use oxc_ast::ast::IdentifierReference;

    struct Forget;

    impl<'a> VisitJs<'a> for Forget {
        crate::hooks!(visit_identifier_reference);

        fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
            it.reference_id.set(None);
        }
    }

    fn named(source: &str) -> Vec<String> {
        let alloc = Allocator::default();
        let parsed = parse_program(&alloc, source);
        let scoping = build_scoping(&parsed.program).scoping;
        let mut names: Vec<String> = called_by_importers(&parsed.program.body, &scoping)
            .unwrap()
            .into_iter()
            .map(|symbol| scoping.symbol_name(symbol).to_string())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn every_export_form_of_a_function_names_what_it_reads() {
        for (source, expected) in [
            ("import './b'; export function f() { a; }", vec!["a"]),
            (
                "import './b'; export default function f() { a; }",
                vec!["a"],
            ),
            (
                "export * from './b'; function f() { a; } export { f };",
                vec!["a", "f"],
            ),
            (
                "export { x } from './b'; function f() { a; } export { f as g };",
                vec!["a", "f"],
            ),
            (
                "import './b'; function g() { a; } export function f() { g(); }",
                vec!["a", "g"],
            ),
        ] {
            assert_eq!(
                named(&format!("{source} const a = 1;")),
                expected,
                "{source}"
            );
        }
    }

    #[test]
    fn a_module_nothing_can_call_early_names_nothing() {
        for source in [
            "export function f() { a; }",
            "import 'fs'; import 'node:path'; export function f() { a; }",
            "import('./b'); export function f() { a; }",
            "import './b'; function f() { a; }",
            "import './b'; export const f = () => a;",
            "import './b'; export class F { m() { a; } }",
        ] {
            assert_eq!(
                named(&format!("{source} const a = 1;")),
                Vec::<String>::new(),
                "{source}"
            );
        }
    }

    #[test]
    fn a_reference_without_an_id_answers_that_nothing_is_known() {
        let alloc = Allocator::default();
        let parsed = parse_program(
            &alloc,
            "import './b'; const a = 1; export function f() { a; }",
        );
        let scoping = build_scoping(&parsed.program).scoping;
        Forget.visit_program(&parsed.program);
        assert!(called_by_importers(&parsed.program.body, &scoping).is_none());
    }
}
