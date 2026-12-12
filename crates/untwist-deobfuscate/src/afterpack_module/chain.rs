use oxc_ast::ast::*;
use oxc_ast_visit::Visit;
use rustc_hash::FxHashMap;

struct Names<'p, 'a> {
    params: &'p [&'a str],
    hit: bool,
}

impl<'b> Visit<'b> for Names<'_, '_> {
    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'b>) {
        self.hit |= self.params.iter().any(|p| *p == it.name.as_str());
    }
}

struct Copies<'k, 'a> {
    params: Vec<&'a str>,
    values: FxHashMap<&'a str, &'k Expression<'a>>,
}

fn param_names<'a>(arrow: &ArrowFunctionExpression<'a>) -> Option<Vec<&'a str>> {
    if arrow.params.rest.is_some() {
        return None;
    }
    arrow
        .params
        .items
        .iter()
        .map(|item| match &item.pattern {
            BindingPattern::BindingIdentifier(id) if item.initializer.is_none() => {
                Some(id.name.as_str())
            }
            _ => None,
        })
        .collect()
}

impl<'k, 'a> Copies<'k, 'a> {
    fn param(&self, expr: &Expression<'a>) -> Option<&'a str> {
        match expr.without_parentheses() {
            Expression::Identifier(id) => self.params.iter().copied().find(|p| *p == id.name),
            _ => None,
        }
    }

    fn quiet_call(&self, expr: &Expression<'a>) -> bool {
        matches!(expr.without_parentheses(), Expression::CallExpression(call)
            if call.arguments.is_empty()
                && !call.optional
                && matches!(call.callee.without_parentheses(), Expression::Identifier(_))
                && self.param(&call.callee).is_none())
    }

    fn tail(&self, expr: &'k Expression<'a>) -> Option<&'k Expression<'a>> {
        match expr.without_parentheses() {
            Expression::SequenceExpression(sequence) => {
                let (last, leading) = sequence.expressions.split_last()?;
                leading
                    .iter()
                    .all(|step| self.quiet_call(step))
                    .then_some(last)
            }
            other => Some(other),
        }
    }

    fn value(&mut self, expr: &'k Expression<'a>) -> Option<&'k Expression<'a>> {
        let expr = self.tail(expr)?;
        if let Expression::AssignmentExpression(assignment) = expr.without_parentheses() {
            let AssignmentTarget::AssignmentTargetIdentifier(target) = &assignment.left else {
                return None;
            };
            let name = self.params.iter().copied().find(|p| *p == target.name)?;
            if assignment.operator != AssignmentOperator::Assign {
                return None;
            }
            let value = self.value(&assignment.right)?;
            self.values.insert(name, value);
            return Some(value);
        }
        match self.param(expr) {
            Some(name) => self.values.get(name).copied(),
            None => self.sealed(expr).then_some(expr),
        }
    }

    fn sealed(&self, expr: &Expression<'a>) -> bool {
        if matches!(
            expr.without_parentheses(),
            Expression::ArrowFunctionExpression(_) | Expression::FunctionExpression(_)
        ) {
            return true;
        }
        let mut names = Names {
            params: &self.params,
            hit: false,
        };
        names.visit_expression(expr);
        !names.hit
    }

    fn step(&mut self, expr: &'k Expression<'a>) -> bool {
        self.quiet_call(expr) || self.value(expr).is_some()
    }

    fn statements(&mut self, body: &'k [Statement<'a>]) -> Option<&'k Expression<'a>> {
        let (last, leading) = body.split_last()?;
        for statement in leading {
            let Statement::ExpressionStatement(statement) = statement else {
                return None;
            };
            if !self.step(&statement.expression) {
                return None;
            }
        }
        let Statement::ReturnStatement(ret) = last else {
            return None;
        };
        self.value(ret.argument.as_ref()?)
    }
}

pub(crate) fn copied_value<'k, 'a>(call: &'k CallExpression<'a>) -> Option<&'k Expression<'a>> {
    let Expression::ArrowFunctionExpression(arrow) = call.callee.without_parentheses() else {
        return None;
    };
    if arrow.r#async || call.optional || !call.arguments.is_empty() {
        return None;
    }
    let mut copies = Copies {
        params: param_names(arrow)?,
        values: FxHashMap::default(),
    };
    if let Some(body) = arrow.get_expression() {
        return copies.value(body);
    }
    let body = arrow.get_function_body()?;
    if !body.directives.is_empty() {
        return None;
    }
    copies.statements(&body.statements)
}
