use oxc_allocator::{Allocator, CloneIn};
use oxc_ast::ast::{Expression, Function, Program, Statement};
use oxc_codegen::{
    Codegen, CodegenOptions, CodegenReturn, CommentOptions, Context, Gen, IndentChar,
};

use std::path::PathBuf;

use oxc_sourcemap::{OwnedSourceMap, SourceMap};

use crate::reflow::{reflow, LineTests};

mod eval_reach;
mod jsx_parens;
mod shadowed_numbers;

pub use shadowed_numbers::Numbers;

#[derive(Clone, Copy, Debug, Default)]
pub struct Seen {
    pub numbers: Numbers,
    pub jsx: bool,
}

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

fn numbers_to_spell(
    code: &str,
    program: &Program<'_>,
    known: Option<Seen>,
    minify: bool,
) -> Option<Numbers> {
    let names = |name: &str| memchr::memmem::find(code.as_bytes(), name.as_bytes()).is_some();
    if !names("Infinity") && !names("NaN") && !(minify && names("1/0")) {
        return None;
    }
    let numbers = known.map_or_else(|| shadowed_numbers::found_in(program), |seen| seen.numbers);
    numbers.needed(minify).then_some(numbers)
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
    known: Option<Seen>,
) -> (String, Option<OwnedSourceMap>) {
    let printed = Codegen::new().with_options(options.clone()).build(program);
    let numbers = numbers_to_spell(&printed.code, program, known, options.minify);
    let jsx = known.map_or_else(
        || jsx_parens::in_program(&printed.code, program),
        |seen| seen.jsx,
    );
    if numbers.is_none() && !jsx {
        return owned(printed);
    }
    let allocator = Allocator::default();
    let mut safe = program.clone_in(&allocator);
    let spelled = numbers.is_some_and(|numbers| {
        shadowed_numbers::rewrite(&mut safe, &allocator, numbers, options.minify)
    });
    let parenthesized = jsx && jsx_parens::add_to_program(&mut safe, &allocator, options.minify);
    if !spelled && !parenthesized {
        return owned(printed);
    }
    owned(Codegen::new().with_options(options).build(&safe))
}

fn codegen(program: &Program<'_>, style: PrintStyle, known: Option<Seen>) -> String {
    let (mut code, _) = built(program, options(style), known);
    code.truncate(code.trim_end().len());
    code.shrink_to_fit();
    code
}

pub fn pretty_codegen(program: &Program<'_>) -> String {
    codegen(program, PrintStyle::Pretty, None)
}

pub fn pretty_codegen_with(program: &Program<'_>, seen: Seen) -> String {
    codegen(program, PrintStyle::Pretty, Some(seen))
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

fn function_source(function: &Function<'_>, options: CodegenOptions) -> String {
    let mut codegen = Codegen::new().with_options(options);
    function.print(&mut codegen, Context::empty());
    unwrapped(codegen.into_source_text())
}

fn printed_alone(function: &Function<'_>, options: CodegenOptions) -> String {
    let printed = function_source(function, options.clone());
    if !jsx_parens::in_function(&printed, function) {
        return printed;
    }
    let allocator = Allocator::default();
    let mut safe = function.clone_in(&allocator);
    if jsx_parens::add_to_function(&mut safe, &allocator, options.minify) {
        return function_source(&safe, options);
    }
    printed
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

pub(crate) fn statements_text(statements: &[Statement<'_>]) -> String {
    let mut codegen = Codegen::new().with_options(options(PrintStyle::Pretty));
    for statement in statements {
        statement.print(&mut codegen, Context::empty());
    }
    codegen.into_source_text()
}

pub fn compact_function_text(function: &Function<'_>) -> String {
    function_text(function, false).replace('\n', "")
}

pub fn print(program: &Program<'_>, style: PrintStyle) -> String {
    let code = codegen(program, style, None);
    match style {
        PrintStyle::Pretty => LineTests::of(program, &code).join(reflow(code)),
        PrintStyle::Compact => code,
    }
}
