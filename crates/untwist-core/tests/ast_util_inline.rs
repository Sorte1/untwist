use oxc_allocator::Allocator;
use oxc_ast::ast::Statement;
use oxc_ast::builder::AstBuilder;
use oxc_codegen::Codegen;
use untwist_core::ast_util::inline::{inline_function_call, returned_expression};
use untwist_core::ast_util::matcher::{call_parts, var_function_or_declaration};
use untwist_core::parse::parse_program;

fn inline(source: &str) -> String {
    try_inline(source).expect("inlined")
}

fn try_inline(source: &str) -> Option<String> {
    let alloc = Allocator::default();
    let parsed = parse_program(&alloc, source);
    let declaration =
        var_function_or_declaration(&parsed.program.body[0]).expect("function declaration");
    let Statement::ExpressionStatement(stmt) = &parsed.program.body[1] else {
        panic!("expression statement");
    };
    let (_callee, arguments) = call_parts(&stmt.expression).expect("call");
    let builder = AstBuilder::new(&alloc);
    let inlined = inline_function_call(declaration.function, arguments, &builder)?;
    let mut codegen = Codegen::new();
    codegen.print_expression(&inlined);
    Some(codegen.into_source_text())
}

#[test]
fn parameters_are_substituted_positionally() {
    assert_eq!(
        inline("function w(a, b) { return b - 938; }\nw(1071, 1077);"),
        "1077 - 938"
    );
    assert_eq!(
        inline("function w(a, b) { return a(b); }\nw(f, 2);"),
        "f(2)"
    );
}

#[test]
fn a_missing_argument_becomes_void_zero() {
    assert_eq!(inline("function w(a, b) { return b; }\nw(1);"), "void 0");
}

#[test]
fn a_spread_argument_in_the_positional_form_is_not_inlined() {
    assert_eq!(
        try_inline("function w(a, b) { return a + b; }\nw(...xs);"),
        None
    );
}

#[test]
fn the_rest_form_forwards_the_spread() {
    assert_eq!(
        inline("function w(a, ...b) { return a(...b); }\nw(f, 1, 2);"),
        "f(1, 2)"
    );
}

#[test]
fn a_rest_taking_function_that_does_not_forward_is_not_inlined() {
    assert_eq!(
        try_inline("function w(a, ...b) { return a + b.length; }\nw(f, 1, 2);"),
        None
    );
}

#[test]
fn a_rest_call_to_a_callee_other_than_the_first_parameter_is_not_inlined() {
    assert_eq!(
        try_inline("function w(a, ...b) { return c(...b); }\nw(f, 1, 2);"),
        None
    );
}

#[test]
fn an_async_or_generator_function_is_not_inlined() {
    for source in [
        "async function w(a, b) { return a + b; }\nw(1, 2);",
        "function* w(a, b) { return a + b; }\nw(1, 2);",
        "async function w(a, ...b) { return a(...b); }\nw(f, 1, 2);",
        "async function* w(f, x) { return f(x); }\nw(g, 1);",
    ] {
        assert_eq!(try_inline(source), None, "{source}");
    }
}

#[test]
fn a_function_with_a_default_parameter_is_not_inlined() {
    for source in [
        "function w(a, b = 5) { return a + b; }\nw(1, undefined);",
        "function w(f, x = 7) { return f(x); }\nw(g);",
        "function w(a = g, ...b) { return a(...b); }\nw(undefined, 1);",
    ] {
        assert_eq!(try_inline(source), None, "{source}");
    }
}

#[test]
fn a_body_that_reads_the_receiver_is_not_inlined() {
    for source in [
        "function w(a) { return this.k + a; }\nw(1);",
        "function w(a) { return arguments[0] + a; }\nw(1);",
        "function w(a) { return new.target || a; }\nw(1);",
    ] {
        assert_eq!(try_inline(source), None, "{source}");
    }
}

#[test]
fn a_return_wrapped_in_single_statement_blocks_is_inlined() {
    assert_eq!(
        inline("function w(a, b) { { { return a(b); } } }\nw(f, 2);"),
        "f(2)"
    );
    assert!(try_inline("function w(a, b) { { g(); return a(b); } }\nw(f, 2);").is_none());
}

#[test]
fn a_parameter_substituted_into_a_shorthand_property_keeps_its_key() {
    assert_eq!(
        inline("function w(__proto__, b) { return { __proto__, b }; }\nw(p, 2);"),
        "({\n\t[\"__proto__\"]: p,\n\tb: 2\n})"
    );
}

#[test]
fn empty_vars_nothing_reads_do_not_hide_the_returned_expression() {
    for body in [
        "var D; return b - 938;",
        "var D, E; var F; return b - 938;",
        "var D; { var E; { return b - 938; } }",
    ] {
        assert_eq!(
            inline(&format!("function w(a, b) {{ {body} }}\nw(1071, 1077);")),
            "1077 - 938",
            "{body}"
        );
    }
}

#[test]
fn a_declaration_that_matters_keeps_the_call() {
    for body in [
        "var D = b; return b - 938;",
        "let D; return b - 938;",
        "var [D] = b; return b - 938;",
        "var D; return b - D;",
        "var D; return () => D;",
        "var b; return b - 938;",
        "var D; return eval(b);",
        "var D; return () => eval(b);",
        "return b - 938; var D;",
        "var D; D++; return b - 938;",
        "function D() {} return b - 938;",
        "var D; return;",
        "var D;",
        "",
    ] {
        assert_eq!(
            try_inline(&format!("function w(a, b) {{ {body} }}\nw(1071, 1077);")),
            None,
            "{body}"
        );
    }
}

#[test]
fn an_empty_var_a_parameter_default_names_keeps_the_function() {
    let alloc = Allocator::default();
    let source = "function w(a, b = D) { var D; return a + b; }";
    let parsed = parse_program(&alloc, source);
    let declaration =
        var_function_or_declaration(&parsed.program.body[0]).expect("function declaration");
    assert!(returned_expression(declaration.function).is_none());
}
