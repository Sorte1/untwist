use oxc_allocator::Allocator;
use oxc_ast::ast::*;
use oxc_span::Span;
use oxc_syntax::operator::{BinaryOperator, UnaryOperator};

use super::guards::{fixed_point_text, splice_guards, Guard};
use super::settle;
use super::state_checker::{state_word, CheckerRun};
use crate::ast_util::prop::member_parts;
use crate::parse::{has_error, parse_program};
use crate::print::{compact_function_text, statements_text};
use crate::text::{self, holds_a_line_terminator};
use crate::visible::holds_a_respelled_character;
use crate::visit_js::{walk_js, VisitJs};

const BREAK: &str = "\n";
const PRINTED_TEST: &str = "(\"\\n\") === -";
const POSITION: &str = "indexOf";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LineTests {
    on_one_line: Vec<bool>,
}

impl LineTests {
    pub fn of(program: &Program<'_>, printed: &str) -> Self {
        if !text::contains(printed, PRINTED_TEST) {
            return Self::default();
        }
        let mut on_one_line = Vec::new();
        let mut note = |function: &Function<'_>| {
            on_one_line.push(was_on_one_line(program.source_text, function.span));
        };
        Tests { note: &mut note }.visit_program(program);
        Self { on_one_line }
    }

    pub fn join(&self, code: String) -> String {
        if !self.on_one_line.contains(&true) {
            return code;
        }
        let guards = self.one_line_texts(&code);
        if guards.is_empty() {
            return code;
        }
        settle(splice_guards(code, Vec::new(), guards).0, true)
    }

    fn one_line_texts(&self, code: &str) -> Vec<Guard> {
        let alloc = Allocator::default();
        let parsed = parse_program(&alloc, code);
        if has_error(&parsed.diagnostics) {
            return Vec::new();
        }
        let mut found: Vec<Option<Guard>> = Vec::new();
        let mut note = |function: &Function<'_>| found.push(one_line_text(code, function));
        Tests { note: &mut note }.visit_program(&parsed.program);
        if found.len() != self.on_one_line.len() {
            return Vec::new();
        }
        found
            .into_iter()
            .zip(&self.on_one_line)
            .filter(|(_, joins)| **joins)
            .filter_map(|(guard, _)| guard)
            .collect()
    }
}

fn was_on_one_line(source: &str, span: Span) -> bool {
    source
        .get(span.start as usize..span.end as usize)
        .is_some_and(|text| {
            text.starts_with("function") && text.ends_with('}') && !text.contains(BREAK)
        })
}

fn one_line_text(code: &str, function: &Function<'_>) -> Option<Guard> {
    let (start, end) = (function.span.start, function.span.end);
    if !holds_a_line_terminator(code.get(start as usize..end as usize)?) {
        return None;
    }
    let text = fixed_point_text(function, &compact_function_text(function), true)?;
    Some((start, end, text))
}

pub(super) struct Found<'k, 'a> {
    pub(super) functions: [&'k Function<'a>; 2],
    region: &'k [Statement<'a>],
    shadowed: bool,
}

pub(super) type Joined = [Option<String>; 2];

pub(super) fn tests_in<'k, 'a>(
    statements: &'k [Statement<'a>],
) -> impl Iterator<Item = Found<'k, 'a>> {
    statements
        .iter()
        .enumerate()
        .filter_map(move |(index, statement)| test_at(statements, index, statement))
}

fn test_at<'k, 'a>(
    statements: &'k [Statement<'a>],
    index: usize,
    statement: &'k Statement<'a>,
) -> Option<Found<'k, 'a>> {
    let Statement::IfStatement(branch) = statement else {
        return None;
    };
    let (function, run) = guarded_check(branch)?;
    let (from, word) = state_word(&statements[..index], &run)?;
    Some(Found {
        functions: [word, function],
        region: &statements[from..=index],
        shadowed: statements[..from]
            .iter()
            .any(|earlier| declares(earlier, run.checker)),
    })
}

fn declares(statement: &Statement<'_>, name: &str) -> bool {
    let Statement::VariableDeclaration(declaration) = statement else {
        return false;
    };
    declaration
        .declarations
        .iter()
        .flat_map(|declarator| declarator.id.get_binding_identifiers())
        .any(|id| id.name == name)
}

fn is_printed_by_its_keyword(function: &Function<'_>) -> bool {
    function.id.is_none() && !function.generator && !function.declare
}

impl Found<'_, '_> {
    pub(super) fn joined(&self, source: &str) -> Option<Joined> {
        let joins = self
            .functions
            .map(|function| was_on_one_line(source, function.span));
        if joins == [false, false] {
            return Some(Joined::default());
        }
        let plain = self
            .functions
            .iter()
            .all(|function| is_printed_by_its_keyword(function));
        if self.shadowed || !plain {
            return None;
        }
        let printed = format!("(function () {{\n{}}});", statements_text(self.region));
        (!holds_a_respelled_character(&printed)).then_some(())?;
        self.read_back(&printed, joins)
    }

    fn read_back(&self, printed: &str, joins: [bool; 2]) -> Option<Joined> {
        let alloc = Allocator::default();
        let parsed = parse_program(&alloc, printed);
        if has_error(&parsed.diagnostics) {
            return None;
        }
        let [Statement::ExpressionStatement(only)] = parsed.program.body.as_slice() else {
            return None;
        };
        let Expression::FunctionExpression(wrapper) = &only.expression else {
            return None;
        };
        let statements = wrapper.body.as_ref()?.statements.as_slice();
        let mut found = tests_in(statements);
        let read = found.next().filter(|_| found.next().is_none())?;
        let [word, function] = read.functions;
        Some(
            [(word, joins[0]), (function, joins[1])].map(|(function, joins)| {
                let (_, _, text) = one_line_text(printed, function).filter(|_| joins)?;
                Some(text)
            }),
        )
    }
}

pub(super) fn spelled_tests(printed: &str) -> usize {
    text::positions(printed, PRINTED_TEST).count()
}

struct Tests<'n> {
    note: &'n mut dyn FnMut(&Function<'_>),
}

impl Tests<'_> {
    fn search(&mut self, statements: &[Statement<'_>]) {
        for found in tests_in(statements) {
            found.functions.into_iter().for_each(&mut *self.note);
        }
    }
}

impl<'a> VisitJs<'a> for Tests<'_> {
    crate::hooks!(visit_function_body, visit_block_statement);

    fn visit_function_body(&mut self, it: &FunctionBody<'a>) {
        self.search(&it.statements);
        walk_js::walk_function_body(self, it);
    }

    fn visit_block_statement(&mut self, it: &BlockStatement<'a>) {
        self.search(&it.body);
        walk_js::walk_block_statement(self, it);
    }
}

fn guarded_check<'k, 'a>(
    branch: &'k IfStatement<'a>,
) -> Option<(&'k Function<'a>, CheckerRun<'k>)> {
    if branch.alternate.is_some() {
        return None;
    }
    let checked = match &branch.consequent {
        Statement::BlockStatement(block) => match block.body.as_slice() {
            [only] => only,
            _ => return None,
        },
        only => only,
    };
    Some((tested_function(&branch.test)?, checker_run(checked)?))
}

fn checker_run<'k>(statement: &'k Statement<'_>) -> Option<CheckerRun<'k>> {
    let Statement::ExpressionStatement(only) = statement else {
        return None;
    };
    let Expression::CallExpression(call) = &only.expression else {
        return None;
    };
    let (made, method) = member_parts(&call.callee)?;
    let Expression::NewExpression(made) = made.without_parentheses() else {
        return None;
    };
    match (&made.callee, made.arguments.as_slice()) {
        (Expression::Identifier(checker), [Argument::Identifier(decoder)])
            if call.arguments.is_empty() =>
        {
            Some(CheckerRun {
                checker: checker.name.as_str(),
                method,
                decoder: decoder.name.as_str(),
            })
        }
        _ => None,
    }
}

fn tested_function<'k, 'a>(test: &'k Expression<'a>) -> Option<&'k Function<'a>> {
    let Expression::BinaryExpression(compared) = test.without_parentheses() else {
        return None;
    };
    if compared.operator != BinaryOperator::StrictEquality || !is_minus_one(&compared.right) {
        return None;
    }
    let Expression::CallExpression(call) = &compared.left else {
        return None;
    };
    let (text, key) = member_parts(&call.callee)?;
    let searched = matches!(call.arguments.as_slice(),
        [Argument::StringLiteral(searched)] if searched.value == BREAK);
    (key == POSITION && searched)
        .then(|| spelled_function(text))
        .flatten()
}

fn is_minus_one(expr: &Expression<'_>) -> bool {
    matches!(expr, Expression::UnaryExpression(minus)
        if minus.operator == UnaryOperator::UnaryNegation
            && matches!(&minus.argument, Expression::NumericLiteral(one) if one.value == 1.0))
}

fn spelled_function<'k, 'a>(text: &'k Expression<'a>) -> Option<&'k Function<'a>> {
    let Expression::BinaryExpression(sum) = text.without_parentheses() else {
        return None;
    };
    let Expression::FunctionExpression(function) = &sum.right else {
        return None;
    };
    let empty = matches!(&sum.left, Expression::StringLiteral(text) if text.value.is_empty());
    let shaped =
        sum.operator == BinaryOperator::Addition && empty && returns_only_a_number(function);
    shaped.then_some(function)
}

fn returns_only_a_number(function: &Function<'_>) -> bool {
    function.params.items.is_empty()
        && function.params.rest.is_none()
        && function.body.as_ref().is_some_and(|body| {
            matches!(body.statements.as_slice(), [Statement::ReturnStatement(only)]
                if matches!(only.argument, Some(Expression::NumericLiteral(_))))
        })
}

#[cfg(test)]
mod tests {
    use oxc_allocator::Allocator;
    use oxc_ast::ast::*;

    use super::{tests_in, Joined};
    use crate::parse::parse_program;
    use crate::print::statements_text;
    use crate::visit_js::{walk_js, VisitJs};

    const DECODER: &str = include_str!("../../tests/data/line_test_decoder.js");

    struct ReadBack<'r> {
        change: &'r dyn Fn(String) -> String,
        read: Vec<Option<Joined>>,
    }

    impl<'a> VisitJs<'a> for ReadBack<'_> {
        crate::hooks!(visit_block_statement);

        fn visit_block_statement(&mut self, it: &BlockStatement<'a>) {
            for found in tests_in(&it.body) {
                let printed = (self.change)(statements_text(found.region));
                self.read.push(found.read_back(&printed, [true, true]));
            }
            walk_js::walk_block_statement(self, it);
        }
    }

    fn read_back(change: &dyn Fn(String) -> String) -> Option<Joined> {
        let alloc = Allocator::default();
        let parsed = parse_program(&alloc, DECODER);
        let mut visitor = ReadBack {
            change,
            read: Vec::new(),
        };
        visitor.visit_program(&parsed.program);
        let [read] = visitor.read.as_slice() else {
            panic!("the decoder holds one test");
        };
        read.clone()
    }

    fn wrapped(body: &str) -> String {
        format!("(function () {{\n{body}}});")
    }

    #[test]
    fn one_test_is_read_back_from_its_own_statements() {
        let joined = read_back(&|text| wrapped(&text));
        let expected = [
            "function () {return \"newState\";}",
            "function () {return 0;}",
        ];
        assert_eq!(joined, Some(expected.map(|text| Some(text.to_string()))));
    }

    #[test]
    fn statements_that_read_back_as_two_tests_or_none_are_refused() {
        assert_eq!(
            read_back(&|text| wrapped(&format!("{text}{}", text.replace('X', "Y")))),
            None
        );
        assert_eq!(read_back(&|_| wrapped("other();")), None);
    }

    #[test]
    fn statements_that_do_not_parse_are_refused() {
        for broken in ["(", "var class;", "var [b];", "try {}"] {
            let read = read_back(&|text| wrapped(&text.replace("before();", broken)));
            assert_eq!(read, None, "{broken}");
        }
    }
}
