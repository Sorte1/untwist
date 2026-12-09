use oxc_allocator::Allocator;
use oxc_ast::ast::{Expression, Function, Program};
use oxc_codegen::{
    Codegen, CodegenOptions, CodegenReturn, CommentOptions, Context, Gen, IndentChar,
};

use std::path::PathBuf;

use oxc_sourcemap::{OwnedSourceMap, SourceMap};

use crate::reflow::reflow;

mod shadowed_numbers;

pub use shadowed_numbers::Numbers;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrintStyle {
    Pretty,
    Compact,
}

fn options(style: PrintStyle) -> CodegenOptions {
    match style {
        PrintStyle::Pretty => CodegenOptions {
            minify: false,
            indent_char: IndentChar::Space,
            indent_width: 2,
            comments: CommentOptions::default(),
            ..CodegenOptions::default()
        },
        PrintStyle::Compact => CodegenOptions {
            minify: true,
            comments: CommentOptions::disabled(),
            ..CodegenOptions::default()
        },
    }
}

fn may_shadow_numbers(code: &str, program: &Program<'_>, known: Option<Numbers>) -> bool {
    let names = |name: &str| memchr::memmem::find(code.as_bytes(), name.as_bytes()).is_some();
    (names("Infinity") || names("NaN"))
        && known.map_or_else(|| shadowed_numbers::needed(program), Numbers::needed)
}

fn owned(printed: CodegenReturn<'_>) -> (String, Option<OwnedSourceMap>) {
    (
        printed.code,
        printed.map.map(SourceMap::into_owned_sourcemap),
    )
}

fn built(
    program: &Program<'_>,
    options: CodegenOptions,
    known: Option<Numbers>,
) -> (String, Option<OwnedSourceMap>) {
    let printed = Codegen::new().with_options(options.clone()).build(program);
    if !may_shadow_numbers(&printed.code, program, known) {
        return owned(printed);
    }
    let allocator = Allocator::default();
    let safe = shadowed_numbers::rewritten(program, &allocator);
    owned(Codegen::new().with_options(options).build(&safe))
}

fn codegen(program: &Program<'_>, style: PrintStyle, known: Option<Numbers>) -> String {
    let (mut code, _) = built(program, options(style), known);
    code.truncate(code.trim_end().len());
    code.shrink_to_fit();
    code
}

pub fn pretty_codegen(program: &Program<'_>) -> String {
    codegen(program, PrintStyle::Pretty, None)
}

pub fn pretty_codegen_with(program: &Program<'_>, numbers: Numbers) -> String {
    codegen(program, PrintStyle::Pretty, Some(numbers))
}

pub fn mapped_codegen(program: &Program<'_>, source: &str) -> (String, Option<OwnedSourceMap>) {
    let options = CodegenOptions {
        comments: CommentOptions::disabled(),
        source_map_path: Some(PathBuf::from(source)),
        ..options(PrintStyle::Pretty)
    };
    let (mut code, map) = built(program, options, None);
    code.truncate(code.trim_end().len());
    (code, map)
}

fn unwrapped(text: String) -> String {
    match text
        .strip_prefix('(')
        .and_then(|inner| inner.strip_suffix(')'))
    {
        Some(inner) => inner.to_string(),
        None => text,
    }
}

fn printed_alone(function: &Function<'_>, options: CodegenOptions) -> String {
    let mut codegen = Codegen::new().with_options(options);
    function.print(&mut codegen, Context::empty());
    unwrapped(codegen.into_source_text())
}

pub fn function_text(function: &Function<'_>, minify: bool) -> String {
    printed_alone(
        function,
        CodegenOptions {
            minify,
            indent_char: IndentChar::Space,
            indent_width: 0,
            comments: CommentOptions::disabled(),
            ..CodegenOptions::default()
        },
    )
}

pub fn expression_text(expr: &Expression<'_>) -> String {
    let mut codegen = Codegen::new().with_options(CodegenOptions {
        comments: CommentOptions::disabled(),
        ..CodegenOptions::default()
    });
    codegen.print_expression(expr);
    codegen.into_source_text()
}

pub fn pretty_function_text(function: &Function<'_>) -> String {
    printed_alone(function, options(PrintStyle::Pretty))
}

pub fn compact_function_text(function: &Function<'_>) -> String {
    function_text(function, false).replace('\n', "")
}

pub fn print(program: &Program<'_>, style: PrintStyle) -> String {
    let code = codegen(program, style, None);
    match style {
        PrintStyle::Pretty => reflow(code),
        PrintStyle::Compact => code,
    }
}
