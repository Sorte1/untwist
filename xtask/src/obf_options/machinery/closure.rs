use oxc_allocator::Allocator;
use oxc_ast::ast::{Argument, CallExpression, Expression, IdentifierReference};
use oxc_ast_visit::{walk, Visit};
use untwist_core::parse::parse_program;

use super::Found;

const NAMESPACE: &str = "$jscomp";
const MARKS: [&str; 5] = [
    "Cannot find global object",
    " is not an iterable or ArrayLike",
    "jscomp_symbol_",
    "$jscomp_hidden_",
    "$jscp$",
];

pub const CLOSURE: [&str; 3] = ["closure_namespace", "closure_polyfills", "closure_runtime"];

pub fn measure_into(source: &str, found: &mut Found) {
    found.add(
        "closure_runtime",
        MARKS.iter().map(|mark| source.matches(mark).count()).sum(),
    );
    let alloc = Allocator::default();
    let parsed = parse_program(&alloc, source);
    let mut runtime = Runtime::default();
    runtime.visit_program(&parsed.program);
    found.add("closure_namespace", runtime.namespace);
    found.add("closure_polyfills", runtime.polyfills);
}

#[derive(Default)]
struct Runtime {
    namespace: usize,
    polyfills: usize,
}

fn is_target(text: &str) -> bool {
    let mut parts = text.split('.');
    let head = parts.next().unwrap_or_default();
    head.starts_with(|c: char| c.is_ascii_uppercase())
        && text.split('.').all(|part| {
            !part.is_empty() && part.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        })
}

fn registers(call: &CallExpression<'_>) -> bool {
    let mut arguments = call.arguments.iter().map(Argument::as_expression);
    let target = matches!(arguments.next(), Some(Some(Expression::StringLiteral(literal)))
        if literal.value.as_str().is_some_and(is_target));
    let factory = matches!(
        arguments.next(),
        Some(Some(Expression::FunctionExpression(_)))
    );
    target && factory && call.arguments.len() <= 4
}

impl<'a> Visit<'a> for Runtime {
    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        if it.name.as_str() == NAMESPACE {
            self.namespace += 1;
        }
    }

    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        if registers(it) {
            self.polyfills += 1;
        }
        walk::walk_call_expression(self, it);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn classes(source: &str) -> Vec<&'static str> {
        let mut found = Found::default();
        measure_into(source, &mut found);
        found.present(&CLOSURE)
    }

    #[test]
    fn each_closure_shape_is_named() {
        assert_eq!(
            classes("var $jscomp = $jscomp || {};"),
            ["closure_namespace"]
        );
        assert_eq!(
            classes(
                "x(\"Array.prototype.includes\", function (a) { return a; }, \"es6\", \"es3\");"
            ),
            ["closure_polyfills"]
        );
        assert_eq!(
            classes("function r() { throw Error(\"Cannot find global object\"); }"),
            ["closure_runtime"]
        );
        assert!(classes("console.log(\"hello\", [1, 2].includes(1));").is_empty());
    }
}
