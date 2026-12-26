use crate::visit_js::{walk_js, VisitJs};
use oxc_ast::ast::*;
use oxc_syntax::operator::{AssignmentOperator, UnaryOperator};
use oxc_syntax::scope::ScopeFlags;

use super::{
    has_no_params, is_named, is_null, is_number, is_reset, param_name, returned, single_var,
    statements_of, var_declaration,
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
    let [caller, callee, ..] = guarded.params.items.as_slice() else {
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
    chosen(statement).is_some()
}

type Chosen<'k, 'a> = (&'k str, &'k ConditionalExpression<'a>);

fn chosen<'k, 'a>(statement: &'k Statement<'a>) -> Option<Chosen<'k, 'a>> {
    if let Statement::ExpressionStatement(step) = statement {
        return assigned_choice(&step.expression);
    }
    match single_var(statement)? {
        (result, Some(Expression::ConditionalExpression(choice))) => Some((result, choice)),
        _ => None,
    }
}

fn assigned_choice<'k, 'a>(step: &'k Expression<'a>) -> Option<Chosen<'k, 'a>> {
    let Expression::AssignmentExpression(assign) = step.without_parentheses() else {
        return None;
    };
    let AssignmentTarget::AssignmentTargetIdentifier(result) = &assign.left else {
        return None;
    };
    match assign.right.without_parentheses() {
        Expression::ConditionalExpression(choice)
            if assign.operator == AssignmentOperator::Assign =>
        {
            Some((result.name.as_str(), choice))
        }
        _ => None,
    }
}

fn guarded_target<'k, 'a>(
    guarded: &'k Function<'a>,
    flag: Option<&'k str>,
) -> Option<&'k Function<'a>> {
    let params = guarded.params.items.len();
    if !(2..=3).contains(&params) || guarded.params.rest.is_some() {
        return None;
    }
    let names = [param_name(guarded, 0)?, param_name(guarded, 1)?];
    let extra = param_name(guarded, 2);
    template_lists(statements_of(guarded)?)
        .into_iter()
        .find_map(|list| {
            matched_target(list, flag, names)
                .into_iter()
                .chain(folded_targets(list, flag, names))
                .find(|(result, _)| extra.is_none_or(|extra| extra == *result))
        })
        .map(|(_, target)| target)
}

type Target<'k, 'a> = (&'k str, &'k Function<'a>);

fn folded_targets<'k, 'a>(
    list: &'k [Statement<'a>],
    flag: Option<&'k str>,
    params: [&'k str; 2],
) -> impl Iterator<Item = Target<'k, 'a>> {
    list.first()
        .map(folded_hand_outs)
        .unwrap_or_default()
        .into_iter()
        .filter_map(move |(result, choice, reset)| {
            let flag = flag.or_else(|| flag_of(choice, params))?;
            let target = run_once_choice(choice, flag, params)?;
            (result != flag && is_reset(reset, flag, is_falsy_reset)).then_some((result, target))
        })
}

fn run_once_choice<'k, 'a>(
    choice: &'k ConditionalExpression<'a>,
    flag: &str,
    [caller, callee]: [&str; 2],
) -> Option<&'k Function<'a>> {
    let target = chosen_function(choice)?;
    (is_named(&choice.test, flag) && runs_once(target, caller, callee)).then_some(target)
}

type FoldedHandOut<'k, 'a> = (&'k str, &'k ConditionalExpression<'a>, &'k Expression<'a>);

fn folded_hand_outs<'k, 'a>(statement: &'k Statement<'a>) -> Vec<FoldedHandOut<'k, 'a>> {
    let mut found = Vec::new();
    let mut pending: Vec<&Expression<'a>> =
        returned(statement).filter(may_fold).into_iter().collect();
    while let Some(expr) = pending.pop() {
        match expr.without_parentheses() {
            Expression::ConditionalExpression(branch) => {
                pending.push(&branch.alternate);
                pending.push(&branch.consequent);
            }
            Expression::SequenceExpression(sequence) => {
                found.extend(folded_hand_out(&sequence.expressions));
                pending.extend(sequence.expressions.last());
            }
            _ => {}
        }
    }
    found
}

fn may_fold(expr: &&Expression<'_>) -> bool {
    matches!(
        expr.without_parentheses(),
        Expression::ConditionalExpression(_) | Expression::SequenceExpression(_)
    )
}

fn folded_hand_out<'k, 'a>(steps: &'k [Expression<'a>]) -> Option<FoldedHandOut<'k, 'a>> {
    let [.., choice, reset, last] = steps else {
        return None;
    };
    let (result, choice) = assigned_choice(choice)?;
    is_named(last, result).then_some((result, choice, reset))
}

fn matched_target<'k, 'a>(
    list: &'k [Statement<'a>],
    flag: Option<&'k str>,
    params: [&'k str; 2],
) -> Option<Target<'k, 'a>> {
    let (first, rest) = list.split_first()?;
    let (result, choice) = chosen(first)?;
    let flag = flag.or_else(|| flag_of(choice, params))?;
    let target = run_once_choice(choice, flag, params)?;
    closes_skipping_declarations(rest, flag, result).then_some((result, target))
}

fn closes_skipping_declarations(rest: &[Statement<'_>], flag: &str, result: &str) -> bool {
    let mut live = rest
        .iter()
        .filter(|statement| !matches!(statement, Statement::FunctionDeclaration(_)));
    let (first, second) = (live.next(), live.next());
    if let (Some(Statement::ExpressionStatement(reset)), Some(last)) = (first, second) {
        if is_reset(&reset.expression, flag, is_falsy_reset)
            && returned(last).is_some_and(|expr| is_named(expr, result))
        {
            return true;
        }
    }
    let Some(Expression::SequenceExpression(sequence)) = first.and_then(returned) else {
        return false;
    };
    matches!(sequence.expressions.as_slice(),
        [reset, last] if is_reset(reset, flag, is_falsy_reset) && is_named(last, result))
}

fn template_lists<'k, 'a>(statements: &'k [Statement<'a>]) -> Vec<&'k [Statement<'a>]> {
    let mut lists = Vec::new();
    let mut pending = Vec::new();
    let mut next = Some(statements);
    while let Some(rest) = next {
        let Some((statement, after)) = rest.split_first() else {
            next = pending.pop();
            continue;
        };
        next = Some(after);
        match statement {
            _ if is_choice(statement) || !folded_hand_outs(statement).is_empty() => {
                lists.push(rest);
            }
            Statement::BlockStatement(block) => {
                pending.extend(unfinished(after));
                next = Some(&block.body);
            }
            Statement::IfStatement(branch) => {
                pending.extend(unfinished(after));
                pending.extend(
                    branch
                        .alternate
                        .as_ref()
                        .map(branch_list)
                        .and_then(unfinished),
                );
                next = Some(branch_list(&branch.consequent));
            }
            _ => {}
        }
    }
    lists
}

fn unfinished<'k, 'a>(statements: &'k [Statement<'a>]) -> Option<&'k [Statement<'a>]> {
    (!statements.is_empty()).then_some(statements)
}

fn branch_list<'k, 'a>(branch: &'k Statement<'a>) -> &'k [Statement<'a>] {
    match branch {
        Statement::BlockStatement(block) => &block.body,
        Statement::IfStatement(_) | Statement::ReturnStatement(_) => std::slice::from_ref(branch),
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

fn is_falsy_reset(expr: &Expression<'_>) -> bool {
    is_falsy_constant(expr) || is_named(expr, "undefined")
}

pub(super) fn is_falsy_constant(expr: &Expression<'_>) -> bool {
    is_false_flag(expr) || is_empty_constant(expr) || is_number(expr, 0.0)
}

fn is_empty_value(expr: &Expression<'_>) -> bool {
    is_empty_constant(expr) || is_named(expr, "undefined")
}

fn is_empty_constant(expr: &Expression<'_>) -> bool {
    is_null(expr)
        || matches!(expr, Expression::UnaryExpression(void)
            if void.operator == UnaryOperator::Void
                && matches!(&void.argument, Expression::NumericLiteral(_)))
}

fn flag_of<'k>(choice: &'k ConditionalExpression<'_>, params: [&str; 2]) -> Option<&'k str> {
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
            && is_empty_value(&it.right);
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

#[cfg(test)]
mod tests {
    use oxc_allocator::Allocator;
    use oxc_ast::ast::Statement;
    use oxc_span::GetSpan;

    use super::template_lists;
    use crate::parse::parse_program;

    fn found(body: &str) -> Vec<String> {
        let alloc = Allocator::default();
        let source = format!("function f() {{{body}}}");
        let parsed = parse_program(&alloc, &source);
        let [Statement::FunctionDeclaration(function)] = parsed.program.body.as_slice() else {
            panic!("{source}");
        };
        let statements = &function.body.as_ref().unwrap().statements;
        template_lists(statements)
            .iter()
            .map(|list| {
                let from = list[0].span().start as usize;
                let to = list[list.len() - 1].span().end as usize;
                source[from..to].to_string()
            })
            .collect()
    }

    #[test]
    fn choices_are_listed_in_the_order_the_body_runs() {
        let body = "if (a) {var x = p ? q : r;x();} else if (b) {y = p ? q : r;} else {z();}\
                    {{var k = p ? q : r;}}\
                    if (c) return u = p ? q : r, f = 0, u;\
                    last = p ? q : r;end();";
        assert_eq!(
            found(body),
            [
                "var x = p ? q : r;x();",
                "y = p ? q : r;",
                "var k = p ? q : r;",
                "return u = p ? q : r, f = 0, u;",
                "last = p ? q : r;end();",
            ]
        );
    }

    #[test]
    fn a_body_without_a_choice_lists_nothing() {
        for body in ["", "a();", "if (a) {b();} else {}", "{{}}return a ? b : c;"] {
            assert!(found(body).is_empty(), "{body}");
        }
    }
}
