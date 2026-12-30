use oxc_ast::ast::{
    ArrayExpression, ArrayExpressionElement, AssignmentTarget, BindingPattern, Expression,
    Function, IdentifierReference, Statement,
};
use oxc_syntax::operator::AssignmentOperator;
use oxc_syntax::scope::ScopeFlags;
use rustc_hash::FxHashSet;
use untwist_core::visit_js::{walk_js, VisitJs};

use super::frames::frames;
use super::named;
use crate::decode::{checksum_from_rotator, DecoderProgram};
use crate::stack;

fn holds_only_texts(array: &ArrayExpression<'_>) -> bool {
    array
        .elements
        .iter()
        .all(|element| matches!(element, ArrayExpressionElement::StringLiteral(_)))
}

fn text_array<'a>(statement: &Statement<'a>) -> Option<&'a str> {
    let Statement::VariableDeclaration(declaration) = statement else {
        return None;
    };
    let [only] = declaration.declarations.as_slice() else {
        return None;
    };
    let (BindingPattern::BindingIdentifier(id), Some(Expression::ArrayExpression(array))) =
        (&only.id, &only.init)
    else {
        return None;
    };
    holds_only_texts(array).then_some(id.name.as_str())
}

fn returned<'e, 'a>(statement: &'e Statement<'a>) -> Option<&'e Expression<'a>> {
    match statement {
        Statement::ReturnStatement(it) => it.argument.as_ref(),
        _ => None,
    }
}

fn hands_out(function: &Expression<'_>, list: &str) -> bool {
    let Expression::FunctionExpression(function) = function.without_parentheses() else {
        return false;
    };
    let Some(body) = &function.body else {
        return false;
    };
    let [only] = body.statements.as_slice() else {
        return false;
    };
    function.params.items.is_empty()
        && !function.generator
        && !function.r#async
        && returned(only)
            .and_then(named)
            .is_some_and(|id| id.name == list)
}

fn becomes_the_list(expr: &Expression<'_>, name: &str, list: &str) -> bool {
    let Expression::AssignmentExpression(it) = expr.without_parentheses() else {
        return false;
    };
    it.operator == AssignmentOperator::Assign
        && matches!(&it.left, AssignmentTarget::AssignmentTargetIdentifier(id) if id.name == name)
        && hands_out(&it.right, list)
}

fn calls_itself(expr: &Expression<'_>, name: &str) -> bool {
    matches!(expr.without_parentheses(), Expression::CallExpression(call)
        if call.arguments.is_empty() && named(&call.callee).is_some_and(|id| id.name == name))
}

fn is_a_text_list(function: &Function<'_>, name: &str) -> bool {
    let Some(body) = &function.body else {
        return false;
    };
    let Some((first, rest)) = body.statements.split_first() else {
        return false;
    };
    let Some(list) = text_array(first) else {
        return false;
    };
    match rest {
        [Statement::ExpressionStatement(rewrite), last] => {
            becomes_the_list(&rewrite.expression, name, list)
                && returned(last).is_some_and(|expr| calls_itself(expr, name))
        }
        [last] => match returned(last).map(Expression::without_parentheses) {
            Some(Expression::SequenceExpression(both)) => {
                matches!(both.expressions.as_slice(), [rewrite, call]
                    if becomes_the_list(rewrite, name, list) && calls_itself(call, name))
            }
            Some(Expression::CallExpression(call)) => {
                call.arguments.is_empty() && becomes_the_list(&call.callee, name, list)
            }
            _ => false,
        },
        _ => false,
    }
}

struct Names<'s> {
    looked_for: &'s FxHashSet<&'s str>,
    found: bool,
}

impl<'a> VisitJs<'a> for Names<'_> {
    untwist_core::hooks!(
        visit_statement,
        visit_expression,
        visit_identifier_reference
    );

    fn visit_statement(&mut self, it: &Statement<'a>) {
        stack::maybe_grow_dyn(&mut || walk_js::walk_statement(self, it));
    }

    fn visit_expression(&mut self, it: &Expression<'a>) {
        stack::maybe_grow_dyn(&mut || walk_js::walk_expression(self, it));
    }

    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        self.found |= self.looked_for.contains(it.name.as_str());
    }
}

fn names_another_decoder(program: &DecoderProgram<'_>) -> bool {
    let all: FxHashSet<&str> = program.decoders.iter().map(|one| one.name).collect();
    program.decoders.iter().any(|one| {
        let others = all.iter().copied().filter(|name| *name != one.name);
        let others: FxHashSet<&str> = others.collect();
        let mut names = Names {
            looked_for: &others,
            found: false,
        };
        names.visit_function(one.function, ScopeFlags::Function);
        names.found
    })
}

fn only_reads_the_list(function: &Function<'_>, name: &str, array: &str) -> bool {
    let frames = frames(function, name, array);
    !frames.loose.contains(array)
        && frames
            .arrays
            .iter()
            .all(|list| frames.written_once(list) && !frames.loose.contains(list))
}

pub(in crate::state::miss_path) fn is_plain(program: &DecoderProgram<'_>) -> bool {
    let array = &program.string_array;
    is_a_text_list(array.function, array.name)
        && program
            .rotator
            .is_none_or(|rotator| checksum_from_rotator(rotator).is_some())
        && !names_another_decoder(program)
        && program
            .decoders
            .iter()
            .all(|one| only_reads_the_list(one.function, one.name, array.name))
}
