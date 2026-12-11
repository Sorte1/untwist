use oxc_allocator::{GetAllocator, TakeIn, Vec as AVec};
use oxc_ast::ast::*;
use oxc_span::{GetSpan, Span, SPAN};
use oxc_str::Ident;
use oxc_syntax::operator::AssignmentOperator;
use rustc_hash::{FxHashMap, FxHashSet};
use untwist_core::pass::Cx;

use super::class_shape::Shapes;
use super::class_super::{parent_of, Parent};

const OBJECT: &str = "Object";

pub struct Unlink {
    child: String,
    parent: String,
}

fn name_of(expression: &Expression<'_>) -> Option<String> {
    match expression.without_parentheses() {
        Expression::Identifier(id) => Some(id.name.to_string()),
        _ => None,
    }
}

pub fn kept_links(
    program: &Program<'_>,
    shapes: &Shapes<'_, '_>,
    converted: &FxHashSet<oxc_syntax::symbol::SymbolId>,
    super_name: &str,
) -> FxHashMap<Span, Unlink> {
    let scoping = shapes.scoping;
    if scoping
        .find_binding(scoping.root_scope_id(), OBJECT.into())
        .is_some()
        || super_name == "prototype"
    {
        return FxHashMap::default();
    }
    program
        .body
        .iter()
        .filter_map(|statement| {
            let (child, parent) = shapes.inherits_call(statement)?;
            let Some(Parent::Symbol(symbol)) = parent_of(child, scoping) else {
                return None;
            };
            parent_of(parent, scoping)?;
            let unlink = Unlink {
                child: name_of(child)?,
                parent: name_of(parent)?,
            };
            let span = statement.span();
            (!converted.contains(&symbol) && !span.is_unspanned()).then_some((span, unlink))
        })
        .collect()
}

fn text<'a>(name: &str, cx: &Cx<'a, '_>) -> Ident<'a> {
    Ident::from(GetAllocator::allocator(cx).alloc_str(name))
}

fn identifier<'a>(name: &str, cx: &Cx<'a, '_>) -> Expression<'a> {
    Expression::new_identifier(SPAN, text(name, cx), cx)
}

fn member<'a>(object: Expression<'a>, property: &str, cx: &Cx<'a, '_>) -> Expression<'a> {
    let property = IdentifierName::new(SPAN, text(property, cx), cx);
    Expression::new_static_member_expression(SPAN, object, property, false, cx)
}

fn assign<'a>(
    object: Expression<'a>,
    property: &str,
    value: Expression<'a>,
    cx: &Cx<'a, '_>,
) -> Statement<'a> {
    let property = IdentifierName::new(SPAN, text(property, cx), cx);
    let target = AssignmentTarget::new_static_member_expression(SPAN, object, property, false, cx);
    let assignment =
        Expression::new_assignment_expression(SPAN, AssignmentOperator::Assign, target, value, cx);
    Statement::new_expression_statement(SPAN, assignment, cx)
}

fn object_call<'a>(
    method: &str,
    arguments: [Expression<'a>; 2],
    cx: &Cx<'a, '_>,
) -> Expression<'a> {
    let callee = member(identifier(OBJECT, cx), method, cx);
    let mut list = AVec::new_in(cx);
    list.extend(arguments.into_iter().map(Argument::from));
    Expression::new_call_expression(SPAN, callee, None, list, false, cx)
}

fn statements<'a>(unlink: &Unlink, super_name: &str, cx: &Cx<'a, '_>) -> [Statement<'a>; 4] {
    let child = || identifier(&unlink.child, cx);
    let parent_prototype = || member(identifier(&unlink.parent, cx), "prototype", cx);
    let create = Expression::new_call_expression(
        SPAN,
        member(identifier(OBJECT, cx), "create", cx),
        None,
        AVec::from_iter_in([Argument::from(parent_prototype())], cx),
        false,
        cx,
    );
    let set_proto = object_call(
        "setPrototypeOf",
        [child(), identifier(&unlink.parent, cx)],
        cx,
    );
    [
        assign(child(), "prototype", create, cx),
        assign(member(child(), "prototype", cx), "constructor", child(), cx),
        Statement::new_expression_statement(SPAN, set_proto, cx),
        assign(child(), super_name, parent_prototype(), cx),
    ]
}

pub fn apply<'a>(
    program: &mut Program<'a>,
    links: &FxHashMap<Span, Unlink>,
    super_name: &str,
    cx: &mut Cx<'a, '_>,
) -> usize {
    if links.is_empty() {
        return 0;
    }
    let old = program.body.take_in(&*cx);
    let mut changes = 0;
    for statement in old {
        match links.get(&statement.span()) {
            Some(unlink) => {
                program.body.extend(statements(unlink, super_name, cx));
                changes += 1;
            }
            None => program.body.push(statement),
        }
    }
    changes
}
