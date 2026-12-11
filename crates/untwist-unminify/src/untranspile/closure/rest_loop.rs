use oxc_allocator::{TakeIn, Vec as AVec};
use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_syntax::operator::{AssignmentOperator, UnaryOperator};
use oxc_syntax::symbol::SymbolId;

use untwist_core::pass::Cx;

use super::chain::resolves_to;

fn is_symbol(expression: &Expression<'_>, symbol: SymbolId, scoping: &Scoping) -> bool {
    matches!(expression.without_parentheses(), Expression::Identifier(id) if resolves_to(id, symbol, scoping))
}

fn member_of<'k, 'a>(expression: &'k Expression<'a>, name: &str) -> Option<&'k Expression<'a>> {
    match expression.without_parentheses() {
        Expression::StaticMemberExpression(member)
            if !member.optional && member.property.name.as_str() == name =>
        {
            Some(&member.object)
        }
        _ => None,
    }
}

fn steps(
    expression: &Expression<'_>,
    step: SymbolId,
    iterator: SymbolId,
    scoping: &Scoping,
) -> bool {
    let Some(Expression::UnaryExpression(unary)) = Some(expression.without_parentheses()) else {
        return false;
    };
    let Some(Expression::AssignmentExpression(assign)) =
        member_of(&unary.argument, "done").map(Expression::without_parentheses)
    else {
        return false;
    };
    let next = matches!(assign.right.without_parentheses(), Expression::CallExpression(call)
        if !call.optional && call.arguments.is_empty()
            && member_of(&call.callee, "next").is_some_and(|object| is_symbol(object, iterator, scoping)));
    unary.operator == UnaryOperator::LogicalNot
        && assign.operator == AssignmentOperator::Assign
        && matches!(&assign.left, AssignmentTarget::AssignmentTargetIdentifier(id) if resolves_to(id, step, scoping))
        && next
}

fn pushes(body: &Statement<'_>, list: SymbolId, step: SymbolId, scoping: &Scoping) -> bool {
    let statement = match body {
        Statement::BlockStatement(block) => match block.body.as_slice() {
            [only] => only,
            _ => return false,
        },
        other => other,
    };
    let Statement::ExpressionStatement(statement) = statement else {
        return false;
    };
    matches!(statement.expression.without_parentheses(), Expression::CallExpression(call)
        if !call.optional
            && member_of(&call.callee, "push").is_some_and(|object| is_symbol(object, list, scoping))
            && matches!(call.arguments.as_slice(), [Argument::StaticMemberExpression(value)]
                if !value.optional && value.property.name.as_str() == "value"
                    && is_symbol(&value.object, step, scoping)))
}

fn declared(declarator: &VariableDeclarator<'_>) -> Option<SymbolId> {
    match &declarator.id {
        BindingPattern::BindingIdentifier(id) => id.symbol_id.get(),
        _ => None,
    }
}

fn empty_array(declarator: &VariableDeclarator<'_>) -> bool {
    matches!(declarator.init.as_ref().map(Expression::without_parentheses),
        Some(Expression::ArrayExpression(array)) if array.elements.is_empty())
}

pub fn drains(statement: &Statement<'_>, iterator: SymbolId, scoping: &Scoping) -> bool {
    tail_drains(statement, iterator, scoping) && head_len(statement) == Some(2)
}

fn head_len(statement: &Statement<'_>) -> Option<usize> {
    let Statement::ForStatement(for_loop) = statement else {
        return None;
    };
    match for_loop.init.as_ref()? {
        ForStatementInit::VariableDeclaration(declaration) => Some(declaration.declarations.len()),
        _ => None,
    }
}

fn stepped_iterator(statement: &Statement<'_>, scoping: &Scoping) -> Option<SymbolId> {
    let Statement::ForStatement(for_loop) = statement else {
        return None;
    };
    let Expression::UnaryExpression(unary) = for_loop.test.as_ref()?.without_parentheses() else {
        return None;
    };
    let Expression::AssignmentExpression(assign) =
        member_of(&unary.argument, "done")?.without_parentheses()
    else {
        return None;
    };
    let Expression::CallExpression(call) = assign.right.without_parentheses() else {
        return None;
    };
    let Expression::Identifier(id) = member_of(&call.callee, "next")?.without_parentheses() else {
        return None;
    };
    scoping.get_reference(id.reference_id.get()?).symbol_id()
}

pub fn split_head<'a>(
    statement: &mut Statement<'a>,
    scoping: &Scoping,
    cx: &Cx<'a, '_>,
) -> Option<Statement<'a>> {
    let iterator = stepped_iterator(statement, scoping)?;
    if head_len(statement)? <= 2 || !tail_drains(statement, iterator, scoping) {
        return None;
    }
    let Statement::ForStatement(for_loop) = statement else {
        return None;
    };
    let Some(ForStatementInit::VariableDeclaration(declaration)) = for_loop.init.as_mut() else {
        return None;
    };
    let keep = declaration.declarations.len() - 2;
    let all = std::mem::replace(&mut declaration.declarations, AVec::new_in(cx));
    let mut head = AVec::new_in(cx);
    for (index, declarator) in all.into_iter().enumerate() {
        if index < keep {
            head.push(declarator);
        } else {
            declaration.declarations.push(declarator);
        }
    }
    Some(Statement::new_variable_declaration(
        oxc_span::SPAN,
        VariableDeclarationKind::Var,
        head,
        false,
        cx,
    ))
}

fn tail_drains(statement: &Statement<'_>, iterator: SymbolId, scoping: &Scoping) -> bool {
    let Statement::ForStatement(for_loop) = statement else {
        return false;
    };
    let Some(ForStatementInit::VariableDeclaration(declaration)) = for_loop.init.as_ref() else {
        return false;
    };
    let [.., step, list] = declaration.declarations.as_slice() else {
        return false;
    };
    let (Some(step_symbol), Some(list_symbol)) = (declared(step), declared(list)) else {
        return false;
    };
    let step_only = scoping.symbol_redeclarations(step_symbol).is_empty()
        && scoping.get_resolved_reference_ids(step_symbol).len() == 2;
    declaration.kind == VariableDeclarationKind::Var
        && step.init.is_none()
        && empty_array(list)
        && step_only
        && scoping.symbol_redeclarations(list_symbol).is_empty()
        && for_loop.update.is_none()
        && for_loop
            .test
            .as_ref()
            .is_some_and(|test| steps(test, step_symbol, iterator, scoping))
        && pushes(&for_loop.body, list_symbol, step_symbol, scoping)
}

pub fn list_binding<'k, 'a>(
    statement: &'k mut Statement<'a>,
) -> Option<&'k mut BindingPattern<'a>> {
    let Statement::ForStatement(for_loop) = statement else {
        return None;
    };
    let Some(ForStatementInit::VariableDeclaration(declaration)) = for_loop.init.as_mut() else {
        return None;
    };
    declaration
        .declarations
        .get_mut(1)
        .map(|declarator| &mut declarator.id)
}

pub fn split_loop_heads<'a>(statements: &mut AVec<'a, Statement<'a>>, cx: &Cx<'a, '_>) {
    if !statements
        .iter()
        .any(|statement| matches!(statement, Statement::ForStatement(_)))
    {
        return;
    }
    let old = statements.take_in(cx);
    for mut statement in old {
        if let Some(head) = split_head(&mut statement, cx.scoping(), cx) {
            statements.push(head);
        }
        statements.push(statement);
    }
}
