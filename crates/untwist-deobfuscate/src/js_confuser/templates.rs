use std::sync::OnceLock;

use oxc_allocator::Allocator;
use oxc_ast::ast::{ExpressionStatement, Statement};
use rustc_hash::{FxHashMap, FxHashSet};
use untwist_core::parse::parse_program;
use untwist_core::semantic::build_scoping;

use super::canon::{self, Lens, TABLE};
use super::names::Names;
use super::tokens::{render, Token};

const PRELUDES: [&str; 1] = [include_str!("templates/prelude.txt")];

const DECODERS: [&str; 1] = [include_str!("templates/decoder.txt")];

const GETTERS: [&str; 1] = [include_str!("templates/getter.txt")];

const MOVED_GETTERS: [&str; 1] = [include_str!("templates/getter-moved.txt")];

const BUFFER_TO_STRING: [&str; 1] = [include_str!("templates/buffer-to-string.txt")];

const MOVED_ASSIGNMENTS: [&str; 1] = [include_str!("templates/assignments-moved.txt")];

const GET_GLOBALS: [&str; 1] = [include_str!("templates/getglobal.txt")];

const SELF_DEFENDING: [&str; 1] = [include_str!("templates/self-defending.txt")];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CffHelper {
    Sum,
    Slice,
    Xor,
    Hash,
}

const CFF_HELPERS: [(CffHelper, &str); 4] = [
    (CffHelper::Sum, include_str!("templates/cff-sum.txt")),
    (CffHelper::Slice, include_str!("templates/cff-slice.txt")),
    (CffHelper::Xor, include_str!("templates/cff-xor.txt")),
    (CffHelper::Hash, include_str!("templates/cff-hash.txt")),
];

pub const PRELUDE_LENGTHS: [usize; 2] = [9, 3];

const INTEGRITY: [(usize, &str); 1] = [(6, include_str!("templates/integrity-6.txt"))];

pub const INTEGRITY_LENGTHS: [usize; 1] = [6];

fn template_source(text: &str) -> String {
    let text = text.trim().replace(TABLE, "\"%TABLE%\"");
    let mut out = String::with_capacity(text.len() + 16);
    let mut quoted = false;
    for c in text.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                out.push(c);
            }
            '@' if !quoted => out.push_str("__label_"),
            other => out.push(other),
        }
    }
    out
}

fn with_table(mut tokens: Vec<Token>) -> Option<(String, Vec<u16>)> {
    let at = tokens.iter().position(|t| matches!(t, Token::Str(_)))?;
    let Token::Str(table) = std::mem::replace(&mut tokens[at], Token::Name(TABLE.to_string()))
    else {
        return None;
    };
    Some((render(&tokens), table))
}

fn compile(text: &str) -> Option<String> {
    compile_with(&template_source(text), 0, text.contains(TABLE))
}

fn compile_with(source: &str, skip: usize, table: bool) -> Option<String> {
    let alloc = Allocator::default();
    let parsed = parse_program(&alloc, source);
    if !parsed.diagnostics.is_empty() {
        return None;
    }
    let sem = build_scoping(&parsed.program);
    let noops = match skip {
        0 => FxHashSet::default(),
        _ => super::names::names(&parsed.program, &sem.scoping).noops(),
    };
    let lens = Lens {
        scoping: &sem.scoping,
        literals: None,
        noops: &noops,
        template: true,
    };
    let tokens = canon::statements(parsed.program.body.get(skip..)?, lens)?;
    match table {
        true => with_table(tokens).map(|(text, _)| text),
        false => Some(render(&tokens)),
    }
}

fn all_templates() -> impl Iterator<Item = &'static str> {
    PRELUDES
        .into_iter()
        .chain(DECODERS)
        .chain(GETTERS)
        .chain(MOVED_GETTERS)
        .chain(BUFFER_TO_STRING)
        .chain(MOVED_ASSIGNMENTS)
        .chain(GET_GLOBALS)
        .chain(SELF_DEFENDING)
        .chain(CFF_HELPERS.iter().map(|(_, t)| *t))
        .chain(INTEGRITY.iter().map(|(_, t)| *t))
}

fn compiled(template: &'static str) -> Option<&'static str> {
    static COMPILED: OnceLock<FxHashMap<usize, Option<String>>> = OnceLock::new();
    COMPILED
        .get_or_init(|| {
            untwist_core::budget::outlasting(|| {
                all_templates()
                    .map(|t| (t.as_ptr() as usize, compile(t)))
                    .collect()
            })
        })
        .get(&(template.as_ptr() as usize))?
        .as_deref()
}

fn listed(list: &[&'static str], found: Option<String>) -> bool {
    found.is_some_and(|found| list.iter().any(|t| compiled(t) == Some(found.as_str())))
}

pub(super) fn at_span<'k, 'a>(
    body: &'k [Statement<'a>],
    span: oxc_span::Span,
) -> Option<&'k Statement<'a>> {
    use oxc_span::GetSpan;
    body.iter().find(|s| s.span() == span)
}

struct GetGlobalAt<'n, 's> {
    span: oxc_span::Span,
    names: &'n Names<'s>,
    found: Option<bool>,
}

impl<'a> oxc_ast_visit::Visit<'a> for GetGlobalAt<'_, '_> {
    fn visit_function(
        &mut self,
        it: &oxc_ast::ast::Function<'a>,
        flags: oxc_syntax::scope::ScopeFlags,
    ) {
        if self.found.is_some() {
            return;
        }
        if it.span == self.span {
            let found = canon::rendered_function(it, self.names.lens());
            self.found = Some(listed(&GET_GLOBALS, found));
            return;
        }
        oxc_ast_visit::walk::walk_function(self, it, flags);
    }
}

pub fn matches_get_global_at(
    program: &oxc_ast::ast::Program<'_>,
    span: oxc_span::Span,
    names: &Names,
) -> bool {
    use oxc_ast_visit::Visit;
    let mut at = GetGlobalAt {
        span,
        names,
        found: None,
    };
    at.visit_program(program);
    at.found.unwrap_or(false)
}

fn text_of(list: &[Statement<'_>], names: &Names) -> Option<String> {
    canon::rendered(list, names.lens())
}

fn one(statement: &Statement<'_>, names: &Names) -> Option<String> {
    text_of(std::slice::from_ref(statement), names)
}

pub fn matches_prelude(run: &[Statement<'_>], names: &Names) -> bool {
    listed(&PRELUDES, text_of(run, names))
}

pub fn matches_get_global(statement: &Statement<'_>, names: &Names) -> bool {
    listed(&GET_GLOBALS, one(statement, names))
}

pub fn matches_self_defending(statement: &ExpressionStatement<'_>, names: &Names) -> bool {
    listed(
        &SELF_DEFENDING,
        canon::rendered_effect(&statement.expression, names.lens()),
    )
}

pub fn matches_integrity(run: &[Statement<'_>], names: &Names) -> bool {
    listed(&INTEGRITY.map(|(_, t)| t), text_of(run, names))
}

fn integrity_after_the_fallback() -> Option<&'static str> {
    static COMPILED: OnceLock<Option<String>> = OnceLock::new();
    COMPILED
        .get_or_init(|| {
            untwist_core::budget::outlasting(|| {
                compile_with(&template_source(INTEGRITY[0].1), 1, false)
            })
        })
        .as_deref()
}

pub fn matches_integrity_after_the_fallback(run: &[Statement<'_>], names: &Names) -> bool {
    run.get(1..)
        .and_then(|rest| text_of(rest, names))
        .is_some_and(|found| integrity_after_the_fallback() == Some(found.as_str()))
}

pub fn cff_helper(statement: &Statement<'_>, names: &Names) -> Option<CffHelper> {
    let found = one(statement, names)?;
    CFF_HELPERS
        .iter()
        .find(|(_, template)| compiled(template) == Some(found.as_str()))
        .map(|(kind, _)| *kind)
}

pub fn matches_getter(statement: &Statement<'_>, names: &Names) -> bool {
    listed(&GETTERS, one(statement, names))
}

pub fn matches_moved_getter(statement: &Statement<'_>, names: &Names) -> bool {
    listed(&MOVED_GETTERS, one(statement, names))
}

pub fn matches_buffer_to_string(statement: &Statement<'_>, names: &Names) -> bool {
    listed(&BUFFER_TO_STRING, one(statement, names))
}

pub fn matches_moved_get_global(statement: &Statement<'_>, names: &Names) -> bool {
    listed(&GET_GLOBALS, one(statement, names))
}

pub fn matches_moved_assignments(run: &[Statement<'_>], names: &Names) -> bool {
    listed(&MOVED_ASSIGNMENTS, text_of(run, names))
}

pub(super) fn decoder_shape(
    statement: &Statement<'_>,
    names: &Names,
) -> Option<(String, Vec<u16>)> {
    with_table(canon::statements(
        std::slice::from_ref(statement),
        names.lens(),
    )?)
}

pub fn matches_decoder(statement: &Statement<'_>, names: &Names) -> Option<Vec<u16>> {
    let (found, table) = decoder_shape(statement, names)?;
    DECODERS
        .iter()
        .any(|t| compiled(t) == Some(found.as_str()))
        .then_some(table)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_template_compiles() {
        for template in all_templates() {
            assert!(compiled(template).is_some(), "{template}");
        }
    }

    #[test]
    fn templates_are_in_normal_form() {
        for template in all_templates() {
            assert_eq!(compiled(template), Some(template.trim()));
        }
    }

    #[test]
    fn the_integrity_template_compiles_without_its_fallback() {
        assert!(integrity_after_the_fallback().is_some_and(|text| text.contains("Math . imul")));
    }

    #[test]
    #[ignore]
    fn normalise_template_files() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/src/js_confuser/templates");
        let scramblers = std::env::var("JSC_SCRAMBLERS").unwrap_or_default();
        for entry in std::fs::read_dir(dir).expect("dir") {
            let path = entry.expect("entry").path();
            let text = std::fs::read_to_string(&path).expect("read");
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("")
                .to_string();
            let scrambler = scramblers
                .split(',')
                .find_map(|pair| pair.strip_prefix(&format!("{name}=")).map(str::to_string));
            let normal = match &scrambler {
                Some(callee) => compile_with(
                    &format!("function {callee}(){{}}\n{}", template_source(&text)),
                    1,
                    text.contains(TABLE),
                ),
                None => compile(&text),
            }
            .expect("compiles");
            std::fs::write(&path, format!("{normal}\n")).expect("write");
        }
    }

    #[test]
    #[ignore]
    fn print_canonical_statements() {
        let path = std::env::var("JSC_DUMP").expect("JSC_DUMP");
        let source = std::fs::read_to_string(path).expect("read");
        let alloc = Allocator::default();
        let parsed = parse_program(&alloc, &source);
        let program = &parsed.program;
        let sem = build_scoping(program);
        let root = super::super::cff::root_body(program);
        let array = root.iter().find_map(|statement| {
            let Statement::VariableDeclaration(d) = statement else {
                return None;
            };
            let [declarator] = d.declarations.as_slice() else {
                return None;
            };
            let (
                oxc_ast::ast::BindingPattern::BindingIdentifier(id),
                Some(oxc_ast::ast::Expression::ArrayExpression(a)),
            ) = (&declarator.id, &declarator.init)
            else {
                return None;
            };
            let values: Option<Vec<untwist_eval::fold::Const>> = a
                .elements
                .iter()
                .map(|e| {
                    e.as_expression()
                        .and_then(super::super::refs::literal_value)
                })
                .collect();
            Some((id.symbol_id.get()?, values?))
        });
        let names = match array {
            Some((symbol, values)) => {
                super::super::names::names(program, &sem.scoping).with_literals(symbol, &values)
            }
            None => super::super::names::names(program, &sem.scoping),
        };
        for template in all_templates() {
            println!("TEMPLATE {}", compiled(template).unwrap_or_default());
        }
        for statement in root {
            println!("STATEMENT {}", one(statement, &names).unwrap_or_default());
        }
        struct Nested<'n, 's>(&'n Names<'s>);
        impl<'a> oxc_ast_visit::Visit<'a> for Nested<'_, '_> {
            fn visit_statement(&mut self, it: &Statement<'a>) {
                if matches!(it, Statement::IfStatement(_)) {
                    println!("NESTED {}", one(it, self.0).unwrap_or_default());
                }
                oxc_ast_visit::walk::walk_statement(self, it);
            }
        }
        oxc_ast_visit::Visit::visit_program(&mut Nested(&names), program);
    }
}
