use oxc_allocator::{Allocator, CloneIn, Vec as AVec};
use oxc_ast::ast::*;
use oxc_ast::builder::AstBuilder;
use oxc_semantic::Scoping;
use oxc_span::SPAN;
use oxc_str::Ident;
use oxc_syntax::operator::{BinaryOperator, LogicalOperator, UnaryOperator};
use oxc_syntax::scope::ScopeId;
use oxc_syntax::symbol::SymbolId;
use untwist_core::print::function_text;

use super::collect::{rest_symbol, symbol_of, unpacks};

pub(super) enum Satellite<'k, 'a> {
    Member,
    Closure(&'k Function<'a>),
}

fn bare_lets(statement: &Statement<'_>) -> bool {
    matches!(statement, Statement::VariableDeclaration(d)
        if d.declarations.iter().all(|d| d.init.is_none() && matches!(d.id, BindingPattern::BindingIdentifier(_))))
}

fn unpacked_names(statement: &Statement<'_>, scoping: &Scoping) -> Option<Vec<SymbolId>> {
    let Statement::ExpressionStatement(expression) = statement else {
        return None;
    };
    let Expression::AssignmentExpression(assign) = &expression.expression else {
        return None;
    };
    let AssignmentTarget::ArrayAssignmentTarget(target) = &assign.left else {
        return None;
    };
    if target.rest.is_some() {
        return None;
    }
    target
        .elements
        .iter()
        .map(|e| match e {
            Some(AssignmentTargetMaybeDefault::AssignmentTargetIdentifier(id)) => {
                scoping.get_reference(id.reference_id.get()?).symbol_id()
            }
            _ => None,
        })
        .collect()
}

fn params<'k, 'a>(
    function: &'k Function<'a>,
    scoping: &Scoping,
) -> Option<(Vec<SymbolId>, &'k [Statement<'a>])> {
    if function.r#async || function.generator {
        return None;
    }
    let body = function.body.as_ref()?;
    if !body.directives.is_empty() {
        return None;
    }
    let statements = body.statements.as_slice();
    let Some(rest) = rest_symbol(function) else {
        let plain = function.params.rest.is_none()
            && function
                .params
                .items
                .iter()
                .all(|p| p.initializer.is_none());
        let names = function
            .params
            .items
            .iter()
            .map(|p| match &p.pattern {
                BindingPattern::BindingIdentifier(id) => id.symbol_id.get(),
                _ => None,
            })
            .collect::<Option<Vec<_>>>()?;
        return plain.then_some((names, statements));
    };
    let lets = statements.iter().take_while(|s| bare_lets(s)).count();
    let unpack = statements.get(lets)?;
    let single_use = scoping.get_resolved_reference_ids(rest).len() == 1;
    if !function.params.items.is_empty() || !single_use || !unpacks(unpack, rest, scoping) {
        return None;
    }
    Some((unpacked_names(unpack, scoping)?, &statements[lets + 1..]))
}

fn returned<'k, 'a>(statement: &'k Statement<'a>) -> Option<&'k Expression<'a>> {
    match statement {
        Statement::ReturnStatement(ret) => ret.argument.as_ref().map(|a| a.without_parentheses()),
        _ => None,
    }
}

fn member_key<'k, 'a>(expr: &'k Expression<'a>) -> Option<(&'k Expression<'a>, &'k str)> {
    match expr.without_parentheses() {
        Expression::StaticMemberExpression(member) => {
            Some((&member.object, member.property.name.as_str()))
        }
        Expression::ComputedMemberExpression(member) => match &member.expression {
            Expression::StringLiteral(key) => Some((&member.object, key.value.as_str()?)),
            _ => None,
        },
        _ => None,
    }
}

pub(super) fn getter_links(
    function: &Function<'_>,
    scoping: &Scoping,
) -> Option<(SymbolId, SymbolId)> {
    let (names, body) = params(function, scoping)?;
    let ([start, length], [only]) = (names.as_slice(), body) else {
        return None;
    };
    let Expression::CallExpression(call) = returned(only)? else {
        return None;
    };
    let [Argument::CallExpression(sliced)] = call.arguments.as_slice() else {
        return None;
    };
    let (packed, key) = member_key(&sliced.callee)?;
    let [Argument::Identifier(from), Argument::BinaryExpression(sum)] = sliced.arguments.as_slice()
    else {
        return None;
    };
    let is = |e: &Expression<'_>, s: SymbolId| symbol_of(e, scoping) == Some(s);
    let summed = sum.operator == BinaryOperator::Addition
        && is(&sum.left, *start)
        && is(&sum.right, *length);
    let from = scoping.get_reference(from.reference_id.get()?).symbol_id() == Some(*start);
    (key == "slice" && summed && from)
        .then(|| {
            Some((
                symbol_of(&call.callee, scoping)?,
                symbol_of(packed, scoping)?,
            ))
        })
        .flatten()
}

pub(super) fn decoder_sink(function: &Function<'_>, scoping: &Scoping) -> Option<SymbolId> {
    let (names, body) = params(function, scoping)?;
    if names.len() != 1 {
        return None;
    }
    let Expression::CallExpression(call) = returned(body.last()?)? else {
        return None;
    };
    let single = matches!(call.arguments.as_slice(), [Argument::Identifier(_)]);
    single.then(|| symbol_of(&call.callee, scoping)).flatten()
}

fn typeof_defined(expr: &Expression<'_>, scoping: &Scoping) -> Option<SymbolId> {
    let Expression::LogicalExpression(logical) = expr.without_parentheses() else {
        return None;
    };
    let Expression::BinaryExpression(compare) = logical.left.without_parentheses() else {
        return None;
    };
    let Expression::UnaryExpression(kind) = &compare.left else {
        return None;
    };
    let undefined =
        matches!(&compare.right, Expression::StringLiteral(s) if s.value == "undefined");
    let symbol = symbol_of(&kind.argument, scoping)?;
    let shaped = logical.operator == LogicalOperator::And
        && compare.operator == BinaryOperator::StrictInequality
        && kind.operator == UnaryOperator::Typeof
        && undefined
        && symbol_of(&logical.right, scoping) == Some(symbol);
    shaped.then_some(symbol)
}

fn decode_branch<'k, 'a>(
    body: &'k [Statement<'a>],
) -> Option<(&'k Expression<'a>, &'k Expression<'a>)> {
    match body.first()? {
        Statement::IfStatement(branch) => {
            let taken = match &branch.consequent {
                Statement::BlockStatement(block) => match block.body.as_slice() {
                    [only] => only,
                    _ => return None,
                },
                other => other,
            };
            Some((&branch.test, returned(taken)?))
        }
        Statement::ReturnStatement(_) => match returned(body.first()?)? {
            Expression::ConditionalExpression(choice) => {
                Some((&choice.test, choice.consequent.without_parentheses()))
            }
            _ => None,
        },
        _ => None,
    }
}

pub(super) fn text_decoding(
    function: &Function<'_>,
    scoping: &Scoping,
) -> Option<(SymbolId, SymbolId)> {
    let (names, body) = params(function, scoping)?;
    let [input] = names.as_slice() else {
        return None;
    };
    let (test, taken) = decode_branch(body)?;
    let decoder = typeof_defined(test, scoping)?;
    let Expression::CallExpression(call) = taken else {
        return None;
    };
    let (object, key) = member_key(&call.callee)?;
    let Expression::NewExpression(made) = object.without_parentheses() else {
        return None;
    };
    let [Argument::NewExpression(view)] = call.arguments.as_slice() else {
        return None;
    };
    let [Argument::Identifier(bytes)] = view.arguments.as_slice() else {
        return None;
    };
    let shaped = key == "decode"
        && made.arguments.is_empty()
        && symbol_of(&made.callee, scoping) == Some(decoder)
        && scoping.get_reference(bytes.reference_id.get()?).symbol_id() == Some(*input);
    shaped
        .then(|| Some((decoder, symbol_of(&view.callee, scoping)?)))
        .flatten()
}

pub(super) fn bound_object(expr: &Expression<'_>, scoping: &Scoping) -> Option<SymbolId> {
    let Expression::LogicalExpression(logical) = expr.without_parentheses() else {
        return None;
    };
    let Expression::CallExpression(call) = logical.left.without_parentheses() else {
        return None;
    };
    let empty = matches!(logical.right.without_parentheses(), Expression::ObjectExpression(o) if o.properties.is_empty());
    let shaped = logical.operator == LogicalOperator::Or && empty && call.arguments.is_empty();
    shaped.then(|| symbol_of(&call.callee, scoping)).flatten()
}

pub(super) fn global_member(
    expr: &Expression<'_>,
    key: &str,
    scoping: &Scoping,
) -> Option<SymbolId> {
    let (object, found) = member_key(expr)?;
    (found == key).then(|| symbol_of(object, scoping)).flatten()
}

fn member_of(expr: &Expression<'_>, object: SymbolId, scoping: &Scoping) -> bool {
    member_key(expr).is_some_and(|(o, _)| symbol_of(o, scoping) == Some(object))
}

fn fallback(expr: &Expression<'_>, object: SymbolId, scoping: &Scoping) -> bool {
    match expr.without_parentheses() {
        Expression::LogicalExpression(logical) => {
            logical.operator == LogicalOperator::Or
                && member_of(&logical.left, object, scoping)
                && matches!(logical.right.without_parentheses(), Expression::Identifier(id)
                    if id.reference_id.get().is_some_and(|r| scoping.get_reference(r).symbol_id().is_none()))
        }
        other => member_of(other, object, scoping),
    }
}

fn quiet_init(expr: &Expression<'_>) -> bool {
    match expr.without_parentheses() {
        Expression::NewExpression(made) => {
            matches!(made.callee, Expression::Identifier(_))
                && made
                    .arguments
                    .iter()
                    .all(|a| matches!(a, Argument::NumericLiteral(_)))
        }
        Expression::ArrayExpression(array) => array.elements.is_empty(),
        Expression::LogicalExpression(logical) => {
            member_key(&logical.left).is_some() && member_key(&logical.right).is_some()
        }
        other => member_key(other).is_some(),
    }
}

fn quiet_local(statement: &Statement<'_>, own: ScopeId, scoping: &Scoping) -> bool {
    match statement {
        Statement::VariableDeclaration(d) => d
            .declarations
            .iter()
            .all(|d| d.init.as_ref().is_none_or(quiet_init)),
        Statement::ExpressionStatement(e) => match &e.expression {
            Expression::AssignmentExpression(assign) => {
                let AssignmentTarget::AssignmentTargetIdentifier(target) = &assign.left else {
                    return false;
                };
                let local = target
                    .reference_id
                    .get()
                    .and_then(|r| scoping.get_reference(r).symbol_id())
                    .is_some_and(|s| scoping.symbol_scope_id(s) == own);
                local
                    && assign.operator == oxc_syntax::operator::AssignmentOperator::Assign
                    && quiet_init(&assign.right)
            }
            _ => false,
        },
        _ => false,
    }
}

fn quiet_closure(function: &Function<'_>, scoping: &Scoping) -> bool {
    let (Some(body), Some(own)) = (function.body.as_ref(), function.scope_id.get()) else {
        return false;
    };
    let Some((last, head)) = body.statements.split_last() else {
        return false;
    };
    let returns_function = matches!(returned(last), Some(Expression::FunctionExpression(_)));
    let quiet = head.iter().all(|s| quiet_local(s, own, scoping));
    returns_function && quiet && function.params.items.is_empty() && function.params.rest.is_none()
}

impl<'k, 'a> Satellite<'k, 'a> {
    pub(super) fn of(
        expr: &'k Expression<'a>,
        object: SymbolId,
        scoping: &Scoping,
    ) -> Option<Self> {
        if fallback(expr, object, scoping) {
            return Some(Satellite::Member);
        }
        let Expression::CallExpression(call) = expr.without_parentheses() else {
            return None;
        };
        let Expression::FunctionExpression(function) = call.callee.without_parentheses() else {
            return None;
        };
        (call.arguments.is_empty() && quiet_closure(function, scoping))
            .then_some(Satellite::Closure(function))
    }
}

fn parameter<'a>(name: &str, ast: &AstBuilder<'a>) -> FormalParameter<'a> {
    let pattern = BindingPattern::new_binding_identifier(SPAN, Ident::from_str_in(name, ast), ast);
    FormalParameter::new(
        SPAN,
        AVec::new_in(ast),
        pattern,
        None,
        None,
        false,
        None,
        false,
        false,
        ast,
    )
}

pub(super) fn plain_text(function: &Function<'_>, scoping: &Scoping) -> Option<String> {
    if function.params.rest.is_none() {
        return Some(function_text(function, false));
    }
    let (names, _) = params(function, scoping)?;
    let names: Vec<&str> = names.iter().map(|s| scoping.symbol_name(*s)).collect();
    let alloc = Allocator::default();
    let ast = AstBuilder::new(&alloc);
    let mut copy = function.clone_in(&alloc);
    let body = copy.body.as_mut()?;
    let lets = body.statements.iter().take_while(|s| bare_lets(s)).count();
    body.statements.remove(lets);
    for statement in body.statements.iter_mut().take(lets) {
        if let Statement::VariableDeclaration(declaration) = statement {
            declaration.declarations.retain(|d| {
                !matches!(&d.id, BindingPattern::BindingIdentifier(id) if names.contains(&id.name.as_str()))
            });
        }
    }
    body.statements
        .retain(|s| !matches!(s, Statement::VariableDeclaration(d) if d.declarations.is_empty()));
    copy.params.rest = None;
    for name in names {
        copy.params.items.push(parameter(name, &ast));
    }
    Some(function_text(&copy, false))
}
