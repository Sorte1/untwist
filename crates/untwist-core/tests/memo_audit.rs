use oxc_allocator::Allocator;
use oxc_ast::ast::{Expression, Statement};
use untwist_core::ast_util::frame_reads::reads_function_frame;
use untwist_core::parse::parse_program;
use untwist_core::pass::edited;
use untwist_core::pass::memo::{audit_memos_for_tests, open, stale_memo_keys_for_tests};
use untwist_core::semantic::build_scoping;

fn set_text(statement: &mut Statement<'_>, text: &'static str) {
    let Statement::ExpressionStatement(statement) = statement else {
        panic!("an expression statement");
    };
    let Expression::StringLiteral(literal) = &mut statement.expression else {
        panic!("a string literal");
    };
    literal.value = text.into();
}

#[test]
#[should_panic(expected = "memo audit")]
fn the_memo_audit_catches_a_key_that_ignores_edits() {
    audit_memos_for_tests(true);
    stale_memo_keys_for_tests(true);
    let alloc = Allocator::default();
    let mut parsed = parse_program(
        &alloc,
        "function g() { return ({ a: g }).arguments; } g(); 'plain';",
    );
    let sem = build_scoping(&parsed.program);
    let _scope = open(&parsed.program);
    assert!(!reads_function_frame(&parsed.program, &sem.scoping));
    set_text(&mut parsed.program.body[2], "__proto__");
    edited();
    reads_function_frame(&parsed.program, &sem.scoping);
}
