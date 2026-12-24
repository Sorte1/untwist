use crate::visit_js::{walk_js, VisitJs};
use oxc_ast::ast::*;
use oxc_syntax::operator::{AssignmentOperator, UnaryOperator};
use oxc_syntax::scope::ScopeFlags;

use super::{
    has_no_params, is_named, is_null, is_reset, param_name, returned, single_var, statements_of,
    var_declaration,
};
use crate::ast_util::literal::{is_false_literal, is_true_literal};

const CALL_ARGUMENTS: &str = "arguments";

pub(super) fn controller_target<'k, 'a>(
    statements: &'k [Statement<'a>],
) -> Option<&'k Function<'a>> {
    let [leading @ .., declaration, handoff] = statements else {
        return None;
    };
    let (flag, Some(init)) = single_var(declaration)? else {
        return None;
    };
    if !is_true_literal(init) {
        return None;
    }
    let Some(Expression::FunctionExpression(guarded)) = returned(handoff) else {
        return None;
    };
    if super::narrowed() || !leading.iter().all(is_leading_declaration) {
        return None;
    }
    guarded_target(guarded, Some(flag))
}

pub(super) fn handed_out_target<'k, 'a>(guarded: &'k Function<'a>) -> Option<&'k Function<'a>> {
    if super::narrowed() {
        return None;
    }
    guarded_target(guarded, None)
}

pub(super) type Forwarded<'a> = [Ident<'a>; 2];

pub(super) fn handed_out_params<'a>(guarded: &Function<'a>) -> Option<Forwarded<'a>> {
    guarded_target(guarded, None)?;
    let [caller, callee] = guarded.params.items.as_slice() else {
        return None;
    };
    match (&caller.pattern, &callee.pattern) {
        (BindingPattern::BindingIdentifier(caller), BindingPattern::BindingIdentifier(callee)) => {
            Some([caller.name, callee.name])
        }
        _ => None,
    }
}

pub(super) fn is_a_target_of(function: &Function<'_>, [caller, callee]: &Forwarded<'_>) -> bool {
    runs_once(function, caller, callee)
}

fn is_leading_declaration(statement: &Statement<'_>) -> bool {
    var_declaration(statement).is_some() && !is_choice(statement)
}

fn is_choice(statement: &Statement<'_>) -> bool {
    matches!(
        single_var(statement),
        Some((_, Some(Expression::ConditionalExpression(_))))
    )
}

fn guarded_target<'k, 'a>(
    guarded: &'k Function<'a>,
    flag: Option<&str>,
) -> Option<&'k Function<'a>> {
    if guarded.params.items.len() != 2 || guarded.params.rest.is_some() {
        return None;
    }
    let names = [param_name(guarded, 0)?, param_name(guarded, 1)?];
    template_lists(statements_of(guarded)?)
        .into_iter()
        .find_map(|list| matched_target(list, flag, names))
}

fn matched_target<'k, 'a>(
    list: &'k [Statement<'a>],
    flag: Option<&str>,
    [caller, callee]: [&str; 2],
) -> Option<&'k Function<'a>> {
    let (first, rest) = list.split_first()?;
    let flag = match flag {
        Some(flag) => flag,
        None => choice_flag(first, [caller, callee])?,
    };
    let (result, target) = guarded_choice(first, flag)?;
    let closed = closes_skipping_declarations(rest, flag, result);
    (closed && runs_once(target, caller, callee)).then_some(target)
}

fn closes_skipping_declarations(rest: &[Statement<'_>], flag: &str, result: &str) -> bool {
    let mut live = rest
        .iter()
        .filter(|statement| !matches!(statement, Statement::FunctionDeclaration(_)));
    let (first, second) = (live.next(), live.next());
    if let (Some(Statement::ExpressionStatement(reset)), Some(last)) = (first, second) {
        if is_reset(&reset.expression, flag, is_false_flag)
            && returned(last).is_some_and(|expr| is_named(expr, result))
        {
            return true;
        }
    }
    let Some(Expression::SequenceExpression(sequence)) = first.and_then(returned) else {
        return false;
    };
    matches!(sequence.expressions.as_slice(),
        [reset, last] if is_reset(reset, flag, is_false_flag) && is_named(last, result))
}

fn template_lists<'k, 'a>(statements: &'k [Statement<'a>]) -> Vec<&'k [Statement<'a>]> {
    let mut lists = Vec::new();
    let mut pending = vec![statements];
    while let Some(rest) = pending.pop() {
        let Some((statement, after)) = rest.split_first() else {
            continue;
        };
        pending.push(after);
        match statement {
            _ if is_choice(statement) => lists.push(rest),
            Statement::BlockStatement(block) => pending.push(&block.body),
            Statement::IfStatement(branch) => {
                pending.extend(branch.alternate.as_ref().map(branch_list));
                pending.push(branch_list(&branch.consequent));
            }
            _ => {}
        }
    }
    lists
}

fn branch_list<'k, 'a>(branch: &'k Statement<'a>) -> &'k [Statement<'a>] {
    match branch {
        Statement::BlockStatement(block) => &block.body,
        Statement::IfStatement(_) => std::slice::from_ref(branch),
        _ => &[],
    }
}

fn is_false_flag(expr: &Expression<'_>) -> bool {
    if is_false_literal(expr) {
        return true;
    }
    matches!(expr.without_parentheses(), Expression::UnaryExpression(not)
        if not.operator == UnaryOperator::LogicalNot
            && matches!(&not.argument, Expression::NumericLiteral(n) if n.value != 0.0 && !n.value.is_nan()))
}

fn choice_flag<'k>(statement: &'k Statement<'_>, params: [&str; 2]) -> Option<&'k str> {
    let (_, Some(Expression::ConditionalExpression(choice))) = single_var(statement)? else {
        return None;
    };
    match &choice.test {
        Expression::Identifier(flag) if !params.contains(&flag.name.as_str()) => {
            Some(flag.name.as_str())
        }
        _ => None,
    }
}

pub(super) fn chosen_function<'k, 'a>(
    choice: &'k ConditionalExpression<'a>,
) -> Option<&'k Function<'a>> {
    match &choice.consequent {
        Expression::FunctionExpression(target)
            if has_no_params(target) && is_empty_function(&choice.alternate) =>
        {
            Some(target)
        }
        _ => None,
    }
}

fn is_empty_function(expr: &Expression<'_>) -> bool {
    matches!(expr, Expression::FunctionExpression(function)
        if has_no_params(function)
            && function.body.as_ref().is_some_and(|body| body.statements.is_empty() && body.directives.is_empty()))
}

fn guarded_choice<'k, 'a>(
    statement: &'k Statement<'a>,
    flag: &str,
) -> Option<(&'k str, &'k Function<'a>)> {
    let (result, Some(Expression::ConditionalExpression(choice))) = single_var(statement)? else {
        return None;
    };
    let target = chosen_function(choice)?;
    is_named(&choice.test, flag).then_some((result, target))
}

struct Forwarding<'n> {
    caller: &'n str,
    callee: &'n str,
    forwards: bool,
    resets: bool,
}

impl<'a> VisitJs<'a> for Forwarding<'_> {
    crate::hooks!(
        visit_function,
        visit_call_expression,
        visit_assignment_expression
    );

    fn visit_function(&mut self, _: &Function<'a>, _: ScopeFlags) {}

    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        self.forwards |= is_forwarding_call(it, self.caller, self.callee);
        walk_js::walk_call_expression(self, it);
    }

    fn visit_assignment_expression(&mut self, it: &AssignmentExpression<'a>) {
        self.resets |= it.operator == AssignmentOperator::Assign
            && matches!(&it.left, AssignmentTarget::AssignmentTargetIdentifier(id) if id.name == self.callee)
            && is_null(&it.right);
        walk_js::walk_assignment_expression(self, it);
    }
}

fn runs_once(target: &Function<'_>, caller: &str, callee: &str) -> bool {
    let Some(body) = &target.body else {
        return false;
    };
    let mut found = Forwarding {
        caller,
        callee,
        forwards: false,
        resets: false,
    };
    found.visit_function_body(body);
    found.forwards && found.resets
}

fn is_forwarding_call(call: &CallExpression<'_>, caller: &str, callee: &str) -> bool {
    let forwards = matches!(call.arguments.as_slice(),
        [Argument::Identifier(this), Argument::Identifier(rest)]
            if this.name == caller && rest.name == CALL_ARGUMENTS);
    !call.optional
        && forwards
        && call
            .callee
            .as_member_expression()
            .is_some_and(|member| !member.optional() && is_named(member.object(), callee))
}
