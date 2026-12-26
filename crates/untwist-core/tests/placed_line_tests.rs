use oxc_allocator::Allocator;
use oxc_ast::ast::*;
use untwist_core::parse::parse_program;
use untwist_core::print::{print, PrintStyle};
use untwist_core::reflow::{print_placing, unplace_names, LineTests};

const DECODER: &str = include_str!("data/line_test_decoder.js");

const ONE_LINE: &str = "function () {return 0;}";

const WORD: &str = "function () {return \"newState\";}";

const ACROSS: &str = "function () {\n      return 0;\n    }";

const TEST: &str = "(\"\\n\") === -1";

struct Outcome {
    code: String,
    settled: bool,
    placed: bool,
}

fn outcome_of<'a>(alloc: &'a Allocator, program: &mut Program<'a>) -> Outcome {
    let printed = print_placing(alloc, program, None);
    let tests = printed.line_tests(program);
    let placed = printed.is_placed();
    let settled = tests == LineTests::default();
    let code = tests.join(printed.finish(None).0);
    Outcome {
        code,
        settled,
        placed,
    }
}

fn outcome(source: &str) -> Outcome {
    let alloc = Allocator::default();
    let mut parsed = parse_program(&alloc, source);
    assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
    let reparsed = print(&parsed.program, PrintStyle::Pretty);
    let outcome = outcome_of(&alloc, &mut parsed.program);
    assert_eq!(outcome.code, reparsed, "{source}");
    outcome
}

fn changed(from: &str, to: &str) -> String {
    assert_eq!(DECODER.matches(from).count(), 1, "{from}");
    DECODER.replacen(from, to, 1)
}

fn assert_parsed_again(source: &str) -> Outcome {
    let outcome = outcome(source);
    assert!(!outcome.settled, "{source}");
    outcome
}

#[test]
fn a_test_placed_while_printing_needs_no_second_parse() {
    let outcome = outcome(DECODER);
    assert!(outcome.settled && outcome.placed);
    assert_eq!(outcome.code.trim_end(), DECODER.trim_end());
}

#[test]
fn a_word_that_still_calls_the_decoder_is_placed_with_its_test() {
    let word = "function () {return k(\"0x2\");}";
    let outcome = outcome(&changed(WORD, word));
    assert!(outcome.settled && outcome.placed);
    assert!(outcome.code.contains(word) && outcome.code.contains(ONE_LINE));
}

#[test]
fn every_decoder_of_an_input_is_placed() {
    let source = format!("{DECODER}{}", DECODER.replace("D", "E"));
    let outcome = outcome(&source);
    assert!(outcome.settled && outcome.placed);
    assert_eq!(outcome.code.matches(ONE_LINE).count(), 2);
}

#[test]
fn a_test_the_input_holds_across_lines_is_left_there_without_a_parse() {
    let source = changed(WORD, "function () {\nreturn \"newState\";\n}");
    let source = source.replace(ONE_LINE, "function () {\nreturn 0;\n}");
    let outcome = outcome(&source);
    assert!(outcome.settled && outcome.placed);
    assert!(!outcome.code.contains(ONE_LINE));
}

#[test]
fn an_input_without_the_test_is_settled() {
    assert!(outcome("var a = [1, 2, 3];").settled);
}

#[test]
fn a_test_inside_an_array_is_parsed_again() {
    let call = DECODER.trim_end().trim_end_matches(';');
    let value = call.strip_prefix("var D = ").unwrap();
    let outcome = assert_parsed_again(&format!("var D = [{value}, 1, 2];"));
    assert!(outcome.code.contains(ONE_LINE));
}

#[test]
fn a_named_function_in_the_test_is_parsed_again() {
    let named = "function tested() {return 0;}";
    let outcome = assert_parsed_again(&changed(ONE_LINE, named));
    assert!(outcome.placed);
    assert!(outcome.code.contains(named));
}

#[test]
fn a_hidden_character_or_a_tab_near_the_test_is_parsed_again() {
    for hidden in ["\u{1}", "\u{202e}", "\t"] {
        let method = format!("before(\"{hidden}\");");
        assert_parsed_again(&changed("before();", &method));
    }
}

#[test]
fn a_print_that_could_not_be_placed_is_parsed_again() {
    let marker = '\u{E000}';
    let outcome = assert_parsed_again(&format!("var marker = \"{marker}\";\n{DECODER}"));
    assert!(!outcome.placed);
    assert!(outcome.code.contains(ONE_LINE));
}

#[test]
fn a_text_that_spells_one_more_test_than_the_program_holds_is_parsed_again() {
    let quoted = format!("{DECODER}var quoted = `{TEST}`;\n");
    let compared = format!("{DECODER}if (other{TEST}) {{\n  done();\n}}\n");
    for source in [quoted, compared] {
        let outcome = assert_parsed_again(&source);
        assert!(!outcome.placed);
        assert!(outcome.code.contains(ONE_LINE));
    }
}

struct Hider;

impl<'a> oxc_ast_visit::VisitJsMut<'a> for Hider {
    fn visit_binary_expression(&mut self, it: &mut BinaryExpression<'a>) {
        if let Expression::FunctionExpression(function) = &mut it.right {
            function.pife = true;
        }
        oxc_ast_visit::walk_js_mut::walk_binary_expression(self, it);
    }
}

struct Wrapper<'a>(&'a Allocator);

impl<'a> oxc_ast_visit::VisitJsMut<'a> for Wrapper<'a> {
    fn visit_binary_expression(&mut self, it: &mut BinaryExpression<'a>) {
        oxc_ast_visit::walk_js_mut::walk_binary_expression(self, it);
        if matches!(it.left, Expression::CallExpression(_)) {
            let ast = oxc_ast::builder::AstBuilder::new(self.0);
            let left = std::mem::replace(
                &mut it.left,
                Expression::new_null_literal(oxc_span::SPAN, &ast),
            );
            it.left = Expression::new_parenthesized_expression(oxc_span::SPAN, left, &ast);
        }
    }
}

#[test]
fn a_program_and_its_text_that_disagree_on_the_tests_end_as_today() {
    let two = format!("{DECODER}{}", DECODER.replace("D", "E"));
    for source in [DECODER, two.as_str()] {
        for hidden in [true, false] {
            let alloc = Allocator::default();
            let mut parsed = parse_program(&alloc, source);
            use oxc_ast_visit::VisitJsMut;
            match hidden {
                true => Wrapper(&alloc).visit_statement(&mut parsed.program.body[0]),
                false => Hider.visit_program(&mut parsed.program),
            }
            let today = print(&parsed.program, PrintStyle::Pretty);
            assert_eq!(outcome_of(&alloc, &mut parsed.program).code, today);
            unplace_names(&mut parsed.program);
        }
    }
}

struct Shadow<'a>(&'a Allocator);

impl<'a> oxc_ast_visit::VisitJsMut<'a> for Shadow<'a> {
    fn visit_variable_declarator(&mut self, it: &mut VariableDeclarator<'a>) {
        let empty = matches!(&it.init, Some(Expression::FunctionExpression(function))
            if function.body.as_ref().is_some_and(|body| body.is_empty()));
        if empty {
            let ast = oxc_ast::builder::AstBuilder::new(self.0);
            it.init = it.init.take().map(|function| {
                Expression::new_parenthesized_expression(oxc_span::SPAN, function, &ast)
            });
        }
        oxc_ast_visit::walk_js_mut::walk_variable_declarator(self, it);
    }
}

#[test]
fn an_earlier_checker_only_the_text_shows_is_parsed_again() {
    use oxc_ast_visit::VisitJsMut;
    let source = DECODER.replace(
        "const X = ",
        "var X = function () {};\n    other();\n    var X = ",
    );
    let alloc = Allocator::default();
    let mut parsed = parse_program(&alloc, &source);
    assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
    Shadow(&alloc).visit_program(&mut parsed.program);
    let today = print(&parsed.program, PrintStyle::Pretty);
    let outcome = outcome_of(&alloc, &mut parsed.program);
    assert!(!outcome.settled && outcome.placed);
    assert_eq!(outcome.code, today);
    assert!(outcome.code.contains(ACROSS));
}

const GUARD: &str = r#"var guard = function () {
  var first = true;
  return function (c, fn) {
    var r = first ? function () {
      DECODER
      if (fn) {
        var x = fn.apply(c, arguments);
        fn = null;
        return x;
      }
    } : function () {};
    first = false;
    return r;
  };
}();
"#;

#[test]
fn an_infinite_number_in_the_word_is_parsed_again_and_printed_as_today() {
    let source = changed(WORD, "function () {return k(\"0x2\", 1e999);}");
    for (shadow, number) in [("", "Infinity"), ("var Infinity = 1;\n", "1 / 0")] {
        let outcome = assert_parsed_again(&format!("{shadow}{source}"));
        assert!(outcome.code.contains(&format!("k(\"0x2\", {number})")));
        assert!(!outcome.code.contains(ONE_LINE));
    }
}

#[test]
fn jsx_beside_the_word_or_in_it_is_printed_as_today() {
    let element = "<a b={c}>{k} text</a>";
    for argument in [element.to_string(), format!("a < {element}, 1e999")] {
        let beside = outcome(&changed("before();", &format!("before({argument});")));
        assert!(beside.settled && beside.placed);
        assert!(beside.code.contains(ONE_LINE));
    }
    for value in [element.to_string(), format!("k({element}, 1e999)")] {
        let word = format!("function () {{return {value};}}");
        assert!(!outcome(&changed(WORD, &word)).code.contains(ONE_LINE));
    }
}

#[test]
fn a_test_inside_a_compacted_guard_is_counted_and_needs_nothing_else() {
    let named = changed(ONE_LINE, "function tested() {return 0;}");
    for decoder in [DECODER, &named] {
        let outcome = outcome(&GUARD.replace("DECODER", decoder));
        assert!(outcome.settled && outcome.placed);
        assert!(outcome
            .code
            .contains("var r = first ? function () {var D = "));
    }
}

#[test]
fn control_the_unjoined_text_really_differs() {
    assert!(DECODER.contains(ONE_LINE) && !DECODER.contains(ACROSS));
}
