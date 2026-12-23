use std::borrow::Cow;

use crate::visit_js::{walk_js, VisitJs};
use oxc_allocator::Allocator;
use oxc_ast::ast::{
    AccessorProperty, ArrowFunctionExpression, AwaitExpression, ForOfStatement, Function, Program,
    PropertyDefinition, Statement, StaticBlock, VariableDeclaration,
};
use oxc_diagnostics::{OxcDiagnostic, Severity};
use oxc_parser::{ParseOptions, Parser};
pub use oxc_span::SourceType;

mod early;
mod unnamed;
mod wrapper_names;
pub use early::{early_errors, parse_failure, Early, ParseFailure};
use oxc_syntax::scope::ScopeFlags;
pub(crate) use unnamed::skip_trivia;

pub struct Parsed<'a> {
    pub program: Program<'a>,
    pub diagnostics: Vec<OxcDiagnostic>,
    pub source_type: SourceType,
    early: Option<Early>,
}

impl Parsed<'_> {
    pub fn take_early(&mut self) -> Early {
        self.early
            .take()
            .unwrap_or_else(|| early_errors(&self.program))
    }
}

pub fn script_source_type() -> SourceType {
    SourceType::cjs().with_jsx(true)
}

fn module_source_type() -> SourceType {
    SourceType::mjs().with_jsx(true)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Reading {
    Plain,
    Checked,
}

pub fn parse_program<'a>(alloc: &'a Allocator, source: &'a str) -> Parsed<'a> {
    program_reading(alloc, source, Reading::Plain)
}

pub fn parse_program_checked<'a>(alloc: &'a Allocator, source: &'a str) -> Parsed<'a> {
    program_reading(alloc, source, Reading::Checked)
}

fn program_reading<'a>(alloc: &'a Allocator, source: &'a str, reading: Reading) -> Parsed<'a> {
    let as_script = parse_recording(alloc, source, script_source_type(), reading).0;
    if !has_error(&as_script.diagnostics) {
        return match wrapper_names::lexical_wrapper_name(&as_script.program) {
            Some(name) => wrapper_goal(alloc, source, (as_script, &name), reading),
            None => as_script,
        };
    }
    let (as_module, module_syntax) = parse_recording(alloc, source, module_source_type(), reading);
    if !has_error(&as_module.diagnostics) {
        return match module_syntax || has_top_level_await(&as_module.program) {
            true => as_module,
            false => as_script,
        };
    }
    if error_count(&as_script.diagnostics) < error_count(&as_module.diagnostics) {
        as_script
    } else {
        as_module
    }
}

fn wrapper_goal<'a>(
    alloc: &'a Allocator,
    source: &'a str,
    (mut as_script, name): (Parsed<'a>, &str),
    reading: Reading,
) -> Parsed<'a> {
    let as_module = parse_recording(alloc, source, module_source_type(), reading).0;
    if !has_error(&as_module.diagnostics) {
        return as_module;
    }
    as_script.diagnostics.push(wrapper_redeclared(
        name,
        ", and the file does not parse as an ES module either",
    ));
    as_script
}

pub fn parse_named_script<'a>(alloc: &'a Allocator, source: &'a str) -> Parsed<'a> {
    named_script_reading(alloc, source, Reading::Plain)
}

pub fn parse_named_script_checked<'a>(alloc: &'a Allocator, source: &'a str) -> Parsed<'a> {
    named_script_reading(alloc, source, Reading::Checked)
}

fn named_script_reading<'a>(alloc: &'a Allocator, source: &'a str, reading: Reading) -> Parsed<'a> {
    let mut as_script = parse_recording(alloc, source, script_source_type(), reading).0;
    if has_error(&as_script.diagnostics) {
        return as_script;
    }
    if let Some(name) = wrapper_names::lexical_wrapper_name(&as_script.program) {
        as_script.diagnostics.push(wrapper_redeclared(&name, "."));
    }
    as_script
}

fn wrapper_redeclared(name: &str, tail: &str) -> OxcDiagnostic {
    OxcDiagnostic::error(format!(
        "Identifier '{name}' has already been declared: node runs this file in its CommonJS \
         wrapper, whose parameter {name} the top-level declaration redeclares{tail}"
    ))
}

pub fn parse_named_module<'a>(alloc: &'a Allocator, source: &'a str) -> Parsed<'a> {
    parse_with(alloc, source, module_source_type())
}

pub fn parse_named_module_checked<'a>(alloc: &'a Allocator, source: &'a str) -> Parsed<'a> {
    parse_with_checked(alloc, source, module_source_type())
}

pub fn parse_with<'a>(
    alloc: &'a Allocator,
    source: &'a str,
    source_type: SourceType,
) -> Parsed<'a> {
    parse_recording(alloc, source, source_type, Reading::Plain).0
}

pub fn parse_with_checked<'a>(
    alloc: &'a Allocator,
    source: &'a str,
    source_type: SourceType,
) -> Parsed<'a> {
    parse_recording(alloc, source, source_type, Reading::Checked).0
}

fn parse_recording<'a>(
    alloc: &'a Allocator,
    source: &'a str,
    source_type: SourceType,
    reading: Reading,
) -> (Parsed<'a>, bool) {
    if reading == Reading::Checked {
        if let Some((program, module_syntax, early)) =
            early::checked_parse(alloc, source, source_type)
        {
            return (
                unnamed_kept(
                    alloc,
                    source,
                    (program, Vec::new(), source_type),
                    Some(early),
                ),
                module_syntax,
            );
        }
    }
    let options = ParseOptions {
        allow_return_outside_function: !source_type.is_module(),
        preserve_parens: false,
        ..ParseOptions::default()
    };
    let ret = Parser::new(alloc, source, source_type)
        .with_options(options)
        .parse();
    let module_syntax = ret.module_record.has_module_syntax;
    let read = (ret.program, ret.diagnostics.into_vec(), source_type);
    (unnamed_kept(alloc, source, read, None), module_syntax)
}

fn unnamed_kept<'a>(
    alloc: &'a Allocator,
    source: &'a str,
    (mut program, diagnostics, source_type): (Program<'a>, Vec<OxcDiagnostic>, SourceType),
    early: Option<Early>,
) -> Parsed<'a> {
    unnamed::keep_unnamed(alloc, source, &mut program);
    if early.is_none() {
        crate::semantic::loop_heads::note_text(source);
    }
    Parsed {
        program,
        diagnostics,
        source_type,
        early,
    }
}

pub fn has_error(diagnostics: &[OxcDiagnostic]) -> bool {
    error_count(diagnostics) > 0
}

pub fn error_count(diagnostics: &[OxcDiagnostic]) -> usize {
    diagnostics
        .iter()
        .filter(|d| d.severity == Severity::Error)
        .count()
}

pub fn strip_bookmarklet(source: &str) -> Cow<'_, str> {
    let Some(rest) = source.strip_prefix("javascript:") else {
        return Cow::Borrowed(source);
    };
    Cow::Owned(decode_percent_segments(rest))
}

fn decode_percent_segments(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let is_escape = bytes[i] == b'%'
            && i + 2 < bytes.len()
            && bytes[i + 1].is_ascii_hexdigit()
            && bytes[i + 2].is_ascii_hexdigit();
        if is_escape {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("00");
            out.push(u8::from_str_radix(hex, 16).unwrap_or(b'%'));
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[derive(Default)]
struct TopLevelAwait {
    found: bool,
}

impl<'a> VisitJs<'a> for TopLevelAwait {
    crate::hooks!(
        visit_statement,
        visit_await_expression,
        visit_for_of_statement,
        visit_variable_declaration,
        visit_function,
        visit_arrow_function_expression,
        visit_static_block,
        visit_property_definition,
        visit_accessor_property
    );

    fn visit_statement(&mut self, it: &Statement<'a>) {
        if !self.found {
            walk_js::walk_statement(self, it);
        }
    }

    fn visit_await_expression(&mut self, _: &AwaitExpression<'a>) {
        self.found = true;
    }

    fn visit_for_of_statement(&mut self, it: &ForOfStatement<'a>) {
        self.found |= it.r#await;
        walk_js::walk_for_of_statement(self, it);
    }

    fn visit_variable_declaration(&mut self, it: &VariableDeclaration<'a>) {
        self.found |= it.kind.is_await_using();
        walk_js::walk_variable_declaration(self, it);
    }

    fn visit_function(&mut self, _: &Function<'a>, _: ScopeFlags) {}

    fn visit_arrow_function_expression(&mut self, _: &ArrowFunctionExpression<'a>) {}

    fn visit_static_block(&mut self, _: &StaticBlock<'a>) {}

    fn visit_property_definition(&mut self, it: &PropertyDefinition<'a>) {
        self.visit_decorators(&it.decorators);
        self.visit_property_key(&it.key);
    }

    fn visit_accessor_property(&mut self, it: &AccessorProperty<'a>) {
        self.visit_decorators(&it.decorators);
        self.visit_property_key(&it.key);
    }
}

fn has_top_level_await(program: &Program<'_>) -> bool {
    let mut scan = TopLevelAwait::default();
    scan.visit_program(program);
    scan.found
}
