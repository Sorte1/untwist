use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_syntax::operator::AssignmentOperator;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::FxHashSet;

use super::shape::{machine_loop, root_scopes, Main};
use super::value::symbol_of;

pub(super) fn main_function<'k, 'a>(statement: &'k Statement<'a>) -> Option<&'k Function<'a>> {
    match statement {
        Statement::FunctionDeclaration(function) => Some(function),
        _ => bound_function(statement).map(|(_, function, _)| function),
    }
}

fn bound_function<'k, 'a>(
    statement: &'k Statement<'a>,
) -> Option<(BoundName<'k, 'a>, &'k Function<'a>, bool)> {
    match statement {
        Statement::VariableDeclaration(declaration) => {
            let [declarator] = declaration.declarations.as_slice() else {
                return None;
            };
            let BindingPattern::BindingIdentifier(id) = &declarator.id else {
                return None;
            };
            match declarator.init.as_ref()?.without_parentheses() {
                Expression::FunctionExpression(function) => {
                    Some((BoundName::Binding(id), function, false))
                }
                _ => None,
            }
        }
        Statement::ExpressionStatement(statement) => {
            let Expression::AssignmentExpression(assign) = &statement.expression else {
                return None;
            };
            let AssignmentTarget::AssignmentTargetIdentifier(id) = &assign.left else {
                return None;
            };
            match (assign.operator, assign.right.without_parentheses()) {
                (AssignmentOperator::Assign, Expression::FunctionExpression(function)) => {
                    Some((BoundName::Reference(id), function, true))
                }
                _ => None,
            }
        }
        _ => None,
    }
}

enum BoundName<'k, 'a> {
    Binding(&'k BindingIdentifier<'a>),
    Reference(&'k IdentifierReference<'a>),
}

impl BoundName<'_, '_> {
    fn symbol(&self, scoping: &Scoping) -> Option<SymbolId> {
        match self {
            BoundName::Binding(id) => id.symbol_id.get(),
            BoundName::Reference(id) => scoping.get_reference(id.reference_id.get()?).symbol_id(),
        }
    }
}

fn declared_bare(statements: &[Statement<'_>]) -> Option<FxHashSet<SymbolId>> {
    let mut declared = FxHashSet::default();
    for statement in statements {
        let Statement::VariableDeclaration(declaration) = statement else {
            return None;
        };
        if declaration.kind != VariableDeclarationKind::Let {
            return None;
        }
        for declarator in &declaration.declarations {
            let BindingPattern::BindingIdentifier(id) = &declarator.id else {
                return None;
            };
            if declarator.init.is_some() || !declared.insert(id.symbol_id.get()?) {
                return None;
            }
        }
    }
    Some(declared)
}

fn target_symbol(target: &AssignmentTarget<'_>, scoping: &Scoping) -> Option<SymbolId> {
    let AssignmentTarget::AssignmentTargetIdentifier(id) = target else {
        return None;
    };
    scoping.get_reference(id.reference_id.get()?).symbol_id()
}

struct Unpacked {
    states: SymbolId,
    scope: SymbolId,
    runtime: SymbolId,
    arg: Option<SymbolId>,
    roots: Vec<String>,
}

fn unpacked(statement: &Statement<'_>, rest: SymbolId, scoping: &Scoping) -> Option<Unpacked> {
    let Statement::ExpressionStatement(statement) = statement else {
        return None;
    };
    let Expression::AssignmentExpression(assign) = &statement.expression else {
        return None;
    };
    let AssignmentTarget::ArrayAssignmentTarget(array) = &assign.left else {
        return None;
    };
    let from_rest = symbol_of(&assign.right, scoping) == Some(rest);
    if assign.operator != AssignmentOperator::Assign || array.rest.is_some() || !from_rest {
        return None;
    }
    let plain = |element: &Option<AssignmentTargetMaybeDefault<'_>>| match element.as_ref()? {
        AssignmentTargetMaybeDefault::AssignmentTargetIdentifier(id) => {
            scoping.get_reference(id.reference_id.get()?).symbol_id()
        }
        _ => None,
    };
    let (states, scope, runtime, arg) = match array.elements.as_slice() {
        [a, b, c] => (plain(a)?, b, plain(c)?, None),
        [a, b, c, d] => (plain(a)?, b, plain(c)?, Some(plain(d)?)),
        _ => return None,
    };
    let Some(AssignmentTargetMaybeDefault::AssignmentTargetWithDefault(scope)) = scope else {
        return None;
    };
    Some(Unpacked {
        states,
        scope: target_symbol(&scope.binding, scoping)?,
        runtime,
        arg,
        roots: root_scopes(&scope.init)?,
    })
}

fn rest_symbol(function: &Function<'_>) -> Option<SymbolId> {
    let plain = function.params.items.is_empty()
        && function.id.is_none()
        && !function.r#async
        && !function.generator;
    let rest = function.params.rest.as_ref().filter(|_| plain)?;
    match &rest.rest.argument {
        BindingPattern::BindingIdentifier(id) => id.symbol_id.get(),
        _ => None,
    }
}

pub(super) fn lifted_main<'k, 'a>(
    statement: &'k Statement<'a>,
    scoping: &Scoping,
    sum: SymbolId,
) -> Option<Main<'k, 'a>> {
    let (name, function, assigned) = bound_function(statement)?;
    let rest = rest_symbol(function)?;
    let body = function.body.as_ref().filter(|b| b.directives.is_empty())?;
    let [head @ .., unpack, looped] = body.statements.as_slice() else {
        return None;
    };
    let locals = unpacked(unpack, rest, scoping)?;
    let declared = declared_bare(head)?;
    let mut own = [locals.states, locals.scope, locals.runtime]
        .into_iter()
        .chain(locals.arg);
    let distinct: FxHashSet<SymbolId> = own.clone().collect();
    if !own.all(|s| declared.contains(&s)) || distinct.len() != declared.len() {
        return None;
    }
    let (end, cases, label) = machine_loop(looped, (scoping, sum, locals.states))?;
    Some(Main {
        symbol: name.symbol(scoping)?,
        assigned,
        function,
        states: locals.states,
        scope: locals.scope,
        runtime: locals.runtime,
        arg: locals.arg,
        roots: locals.roots,
        end,
        cases,
        label,
    })
}
