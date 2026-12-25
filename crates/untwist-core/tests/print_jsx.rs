use oxc_allocator::Allocator;
use oxc_ast::ast::{Expression, Statement};
use oxc_span::ContentEq;
use untwist_core::parse::parse_program;
use untwist_core::print::{pretty_function_text, print, PrintStyle};

const HEADS: [&str; 10] = [
    "(<b/>).a",
    "(<b/>)?.a",
    "(<b/>)[-1]",
    "(<b/>)(1)",
    "(<b/>)?.(1)",
    "new (<b/>)()",
    "(<b/>)`x`",
    "(<></>).a",
    "class extends (<b/>) {}",
    "class { #x; m() { return (<b/>).#x; } }",
];

const BEFORE_LESS_THAN: [&str; 17] = [
    "(<b/>) < c",
    "(<b>x</b>) < c",
    "(<></>) < c",
    "a + (<b/>) < c",
    "a ** (<b/>) < c",
    "a ** b ** (<b/>) < c",
    "a << (<b/>) < c",
    "!(<b/>) < c",
    "typeof (<b/>) < c",
    "-(-(<b/>)) < c",
    "c < (<b/>) < d",
    "c in (<b/>) < d",
    "(<b/>) < c > d",
    "(<b/>) < (<i/>)",
    "(<b/>) < -1",
    "(<b/>) < (c, d)",
    "async () => (await (<b/>)) < c",
];

const COMMAS: [&str; 6] = [
    "<b a={(a, d)}/>",
    "<b>{(a, d)}</b>",
    "<>{(a, d)}</>",
    "<b a={((a, c), d)}/>",
    "<b a={(a, (<i/>) < d)}/>",
    "<b a={() => (a, d)}/>",
];

const AFTER_AN_OPERATOR: [&str; 9] = [
    "c < (<b/>)",
    "c < (<b/>) + 1",
    "c << (<b/>)",
    "c << (<b/>) * 2",
    "c <= (<b/>)",
    "c > (<b/>)",
    "c >> (<b/>)",
    "c / (<b/>)",
    "c ? (<b/>) : (<i/>)",
];

const UNCHANGED: [&str; 14] = [
    "<b /> <= 3",
    "<b /> << 2",
    "<b /> > c",
    "<b /> >= c",
    "<b /> >> c",
    "<b /> in c",
    "<b /> instanceof c",
    "<b /> / 2",
    "<b /> + 1",
    "<b /> ? 1 : 2",
    "(<b /> == a) < c",
    "<b {...(a, d)} />",
    "<b a={d} />",
    "c < <b />",
];

const STYLES: [PrintStyle; 2] = [PrintStyle::Pretty, PrintStyle::Compact];

fn printed(source: &str, style: PrintStyle) -> String {
    let alloc = Allocator::default();
    let parsed = parse_program(&alloc, source);
    assert!(parsed.diagnostics.is_empty(), "{source}");
    print(&parsed.program, style)
}

fn reads_as(text: &str, source: &str) {
    let alloc = Allocator::default();
    let expected = parse_program(&alloc, source);
    let actual = parse_program(&alloc, text);
    assert!(
        actual.diagnostics.is_empty(),
        "{source} printed as {text}: {:?}",
        actual.diagnostics
    );
    assert!(
        actual.program.body.content_eq(&expected.program.body),
        "{source} printed as {text}"
    );
}

fn every_shape() -> impl Iterator<Item = &'static str> {
    HEADS
        .into_iter()
        .chain(BEFORE_LESS_THAN)
        .chain(COMMAS)
        .chain(AFTER_AN_OPERATOR)
        .chain(UNCHANGED)
}

#[test]
fn every_jsx_shape_prints_as_text_that_reads_as_the_same_tree() {
    for shape in every_shape() {
        let source = format!("console.log({shape});");
        for style in STYLES {
            reads_as(&printed(&source, style), &source);
        }
    }
}

#[test]
fn jsx_keeps_its_parentheses_as_an_object_a_callee_and_a_parent_class() {
    for shape in HEADS {
        let source = format!("console.log({shape});");
        let text = printed(&source, PrintStyle::Pretty);
        assert!(
            text.contains("(<b />)") || text.contains("(<></>)"),
            "{text}"
        );
    }
}

#[test]
fn jsx_that_needs_no_parentheses_prints_without_them() {
    for shape in UNCHANGED {
        assert_eq!(
            printed(&format!("console.log({shape});"), PrintStyle::Pretty),
            format!("console.log({shape});")
        );
    }
}

#[test]
fn a_function_printed_alone_keeps_the_parentheses_of_its_jsx() {
    let alloc = Allocator::default();
    let source = "(function () { return (<b/>) < c; });";
    let parsed = parse_program(&alloc, source);
    let Statement::ExpressionStatement(statement) = &parsed.program.body[0] else {
        panic!("a statement");
    };
    let Expression::FunctionExpression(function) = &statement.expression else {
        panic!("a function");
    };
    reads_as(&format!("({});", pretty_function_text(function)), source);
}
