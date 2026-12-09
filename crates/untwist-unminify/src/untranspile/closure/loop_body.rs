use oxc_allocator::{GetAllocator, TakeIn, Vec as AVec};
use oxc_ast::ast::*;
use oxc_span::SPAN;
use oxc_str::Ident;
use oxc_syntax::operator::AssignmentOperator;
use rustc_hash::FxHashSet;
use untwist_core::pass::Cx;
use untwist_core::visit_js::{walk_js, VisitJs};

struct Mentions<'n> {
    names: &'n [String],
    found: FxHashSet<String>,
}

impl<'a> VisitJs<'a> for Mentions<'_> {
    untwist_core::hooks!(visit_identifier_reference);

    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        let name = it.name.as_str();
        if self.names.iter().any(|wanted| wanted == name) {
            self.found.insert(name.to_string());
        }
        walk_js::walk_identifier_reference(self, it);
    }
}

fn mentions_in_statement(statement: &Statement<'_>, names: &[String]) -> FxHashSet<String> {
    let mut mentions = Mentions {
        names,
        found: FxHashSet::default(),
    };
    mentions.visit_statement(statement);
    mentions.found
}

fn mentions_in_expression(expression: &Expression<'_>, names: &[String]) -> FxHashSet<String> {
    let mut mentions = Mentions {
        names,
        found: FxHashSet::default(),
    };
    mentions.visit_expression(expression);
    mentions.found
}

fn ident<'a>(name: &str, cx: &Cx<'a, '_>) -> Ident<'a> {
    let text: &'a str = GetAllocator::allocator(cx).alloc_str(name);
    Ident::from(text)
}

fn let_statement<'a>(
    declarators: impl IntoIterator<Item = (String, Option<Expression<'a>>)>,
    cx: &Cx<'a, '_>,
) -> Statement<'a> {
    let list = AVec::from_iter_in(
        declarators.into_iter().map(|(name, init)| {
            let id = BindingPattern::new_binding_identifier(SPAN, ident(&name, cx), cx);
            VariableDeclarator::new(SPAN, id, None, init, false, cx)
        }),
        cx,
    );
    Statement::new_variable_declaration(SPAN, VariableDeclarationKind::Let, list, false, cx)
}

fn split_sequences<'a>(
    statements: AVec<'a, Statement<'a>>,
    cx: &Cx<'a, '_>,
) -> AVec<'a, Statement<'a>> {
    let mut out = AVec::new_in(cx);
    for statement in statements {
        match statement {
            Statement::ExpressionStatement(expression)
                if matches!(expression.expression, Expression::SequenceExpression(_)) =>
            {
                let Expression::SequenceExpression(sequence) = expression.unbox().expression else {
                    continue;
                };
                for part in sequence.unbox().expressions {
                    out.push(Statement::new_expression_statement(SPAN, part, cx));
                }
            }
            other => out.push(other),
        }
    }
    out
}

fn pending_name(target: &AssignmentTarget<'_>, pending: &[String]) -> Option<String> {
    let AssignmentTarget::AssignmentTargetIdentifier(id) = target else {
        return None;
    };
    let name = id.name.as_str();
    pending
        .iter()
        .any(|wanted| wanted == name)
        .then(|| name.to_string())
}

fn pattern_names(pattern: &ArrayAssignmentTarget<'_>, pending: &[String]) -> Option<Vec<String>> {
    if pattern.rest.is_some() {
        return None;
    }
    let mut names: Vec<String> = Vec::new();
    for element in pattern.elements.iter().flatten() {
        let AssignmentTargetMaybeDefault::AssignmentTargetIdentifier(id) = element else {
            return None;
        };
        let name = id.name.as_str().to_string();
        if !pending.contains(&name) || names.contains(&name) {
            return None;
        }
        names.push(name);
    }
    (!names.is_empty()).then_some(names)
}

fn assignment<'k, 'a>(statement: &'k Statement<'a>) -> Option<&'k AssignmentExpression<'a>> {
    let Statement::ExpressionStatement(expression) = statement else {
        return None;
    };
    match &expression.expression {
        Expression::AssignmentExpression(assign)
            if assign.operator == AssignmentOperator::Assign =>
        {
            Some(assign)
        }
        _ => None,
    }
}

fn targets(assign: &AssignmentExpression<'_>, pending: &[String]) -> Option<Vec<String>> {
    match &assign.left {
        AssignmentTarget::ArrayAssignmentTarget(pattern) => pattern_names(pattern, pending),
        other => pending_name(other, pending).map(|name| vec![name]),
    }
}

fn mergeable(statement: &Statement<'_>, pending: &[String], seen: &FxHashSet<String>) -> bool {
    let Some(assign) = assignment(statement) else {
        return false;
    };
    let Some(names) = targets(assign, pending) else {
        return false;
    };
    let read = mentions_in_expression(&assign.right, pending);
    names
        .iter()
        .all(|name| !seen.contains(name) && !read.contains(name))
}

fn binding<'a>(target: &AssignmentTarget<'a>, cx: &Cx<'a, '_>) -> Option<BindingPattern<'a>> {
    match target {
        AssignmentTarget::AssignmentTargetIdentifier(id) => Some(
            BindingPattern::new_binding_identifier(SPAN, ident(id.name.as_str(), cx), cx),
        ),
        AssignmentTarget::ArrayAssignmentTarget(pattern) => {
            let elements = pattern.elements.iter().map(|element| match element {
                Some(AssignmentTargetMaybeDefault::AssignmentTargetIdentifier(id)) => Some(
                    BindingPattern::new_binding_identifier(SPAN, ident(id.name.as_str(), cx), cx),
                ),
                _ => None,
            });
            let elements = AVec::from_iter_in(elements, cx);
            Some(BindingPattern::new_array_pattern(SPAN, elements, None, cx))
        }
        _ => None,
    }
}

fn merge_one<'a>(
    statement: &mut Statement<'a>,
    pending: &[String],
    cx: &Cx<'a, '_>,
) -> Vec<String> {
    let Some(names) = assignment(statement).and_then(|assign| targets(assign, pending)) else {
        return Vec::new();
    };
    let Statement::ExpressionStatement(expression) = statement else {
        return Vec::new();
    };
    let Expression::AssignmentExpression(assign) = &mut expression.expression else {
        return Vec::new();
    };
    let Some(id) = binding(&assign.left, cx) else {
        return Vec::new();
    };
    let value = assign.right.take_in(cx);
    let declarator = VariableDeclarator::new(SPAN, id, None, Some(value), false, cx);
    *statement = Statement::new_variable_declaration(
        SPAN,
        VariableDeclarationKind::Let,
        AVec::from_iter_in([declarator], cx),
        false,
        cx,
    );
    names
}

fn merge<'a>(
    statements: &mut AVec<'a, Statement<'a>>,
    names: &[String],
    cx: &Cx<'a, '_>,
) -> Vec<String> {
    let hoisting = statements
        .iter()
        .any(|statement| matches!(statement, Statement::FunctionDeclaration(_)));
    let mut seen = FxHashSet::default();
    let mut merged = Vec::new();
    if hoisting {
        return merged;
    }
    for statement in statements.iter_mut() {
        let mentioned = mentions_in_statement(statement, names);
        if mergeable(statement, names, &seen) {
            merged.extend(merge_one(statement, names, cx));
        }
        seen.extend(mentioned);
    }
    merged
}

pub fn declare_body<'a>(body: &mut Statement<'a>, names: &[String], cx: &Cx<'a, '_>) {
    if !matches!(body, Statement::BlockStatement(_)) {
        let only = body.take_in(cx);
        *body = Statement::new_block_statement(SPAN, AVec::from_iter_in([only], cx), cx);
    }
    let Statement::BlockStatement(block) = body else {
        return;
    };
    let statements = block.body.take_in(cx);
    block.body = split_sequences(statements, cx);
    let merged = merge(&mut block.body, names, cx);
    let unmerged: Vec<(String, Option<Expression<'_>>)> = names
        .iter()
        .filter(|name| !merged.contains(name))
        .map(|name| (name.clone(), None))
        .collect();
    if !unmerged.is_empty() {
        block.body.insert(0, let_statement(unmerged, cx));
    }
}
