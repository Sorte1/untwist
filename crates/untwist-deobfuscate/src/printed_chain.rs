use oxc_ast::ast::*;

fn below<'k, 'a>(expr: &'k Expression<'a>) -> Option<&'k Expression<'a>> {
    match expr.without_parentheses() {
        Expression::CallExpression(call) => Some(&call.callee),
        Expression::ChainExpression(chain) => match &chain.expression {
            ChainElement::CallExpression(call) => Some(&call.callee),
            element => element.as_member_expression().map(MemberExpression::object),
        },
        other => other.as_member_expression().map(MemberExpression::object),
    }
}

pub(crate) fn links<'k, 'a>(expr: &'k Expression<'a>) -> impl Iterator<Item = &'k Expression<'a>> {
    std::iter::successors(Some(expr), |link| below(link))
}

pub(crate) fn links_under<'k, 'a>(
    expr: &'k Expression<'a>,
) -> impl Iterator<Item = &'k Expression<'a>> {
    std::iter::successors(below(expr), |link| below(link))
}

pub(crate) fn method_callee<'k, 'a>(expr: &'k Expression<'a>) -> Option<&'k MemberExpression<'a>> {
    let callee = match expr.without_parentheses() {
        Expression::CallExpression(call) => &call.callee,
        Expression::ChainExpression(chain) => match &chain.expression {
            ChainElement::CallExpression(call) => &call.callee,
            _ => return None,
        },
        _ => return None,
    };
    callee.without_parentheses().as_member_expression()
}
