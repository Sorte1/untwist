use oxc_allocator::{Box as ABox, TakeIn, Vec as AVec};
use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_span::SPAN;
use oxc_syntax::operator::AssignmentOperator;
use oxc_syntax::scope::ScopeId;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::FxHashSet;
use untwist_core::pass::Cx;

use super::rest::{arguments_reads, simple};

struct Lift {
    param: usize,
    declared: FxHashSet<SymbolId>,
    leading_var: bool,
}

fn symbol_of(target: &AssignmentTarget<'_>, scope: ScopeId, scoping: &Scoping) -> Option<SymbolId> {
    let AssignmentTarget::AssignmentTargetIdentifier(id) = target else {
        return None;
    };
    match id.reference_id.get() {
        Some(reference) => scoping.get_reference(reference).symbol_id(),
        None => scoping.get_binding(scope, id.name),
    }
}

fn targets(
    pattern: &ArrayAssignmentTarget<'_>,
    scope: ScopeId,
    scoping: &Scoping,
) -> Option<Vec<SymbolId>> {
    let mut out = Vec::new();
    for element in pattern.elements.iter().flatten() {
        let target = match element {
            AssignmentTargetMaybeDefault::AssignmentTargetWithDefault(it) => &it.binding,
            other => other.as_assignment_target()?,
        };
        out.push(symbol_of(target, scope, scoping)?);
    }
    if let Some(rest) = &pattern.rest {
        out.push(symbol_of(&rest.target, scope, scoping)?);
    }
    Some(out)
}

fn single(symbol: SymbolId, scoping: &Scoping) -> bool {
    scoping.symbol_redeclarations(symbol).is_empty()
}

fn param_index(params: &FormalParameters<'_>, symbol: SymbolId) -> Option<usize> {
    params.items.iter().position(|item| {
        matches!(&item.pattern, BindingPattern::BindingIdentifier(id) if id.symbol_id.get() == Some(symbol))
    })
}

fn declared(statement: &Statement<'_>) -> Option<FxHashSet<SymbolId>> {
    let Statement::VariableDeclaration(declaration) = statement else {
        return None;
    };
    if declaration.kind != VariableDeclarationKind::Var {
        return None;
    }
    declaration
        .declarations
        .iter()
        .map(|declarator| match &declarator.id {
            BindingPattern::BindingIdentifier(id) if declarator.init.is_none() => {
                id.symbol_id.get()
            }
            _ => None,
        })
        .collect()
}

fn assignment<'k, 'a>(statement: &'k Statement<'a>) -> Option<&'k AssignmentExpression<'a>> {
    let Statement::ExpressionStatement(it) = statement else {
        return None;
    };
    match &it.expression {
        Expression::AssignmentExpression(assignment)
            if assignment.operator == AssignmentOperator::Assign =>
        {
            Some(assignment)
        }
        _ => None,
    }
}

fn plan(function: &Function<'_>, scoping: &Scoping) -> Option<Lift> {
    if !simple(function) {
        return None;
    }
    let body = function.body.as_ref()?;
    if arguments_reads(body) > 0 {
        return None;
    }
    let first = body.statements.first()?;
    let (declared, leading_var, at) = match declared(first) {
        Some(found) => (found, true, 1),
        None => (FxHashSet::default(), false, 0),
    };
    let assigned = assignment(body.statements.get(at)?)?;
    let AssignmentTarget::ArrayAssignmentTarget(pattern) = &assigned.left else {
        return None;
    };
    let Expression::Identifier(source) = &assigned.right else {
        return None;
    };
    let param_symbol = scoping
        .get_reference(source.reference_id.get()?)
        .symbol_id()?;
    let param = param_index(&function.params, param_symbol)?;
    let found = targets(pattern, function.scope_id.get()?, scoping)?;
    let distinct: FxHashSet<SymbolId> = found.iter().copied().collect();
    let fits = distinct.len() == found.len()
        && found
            .iter()
            .all(|symbol| *symbol == param_symbol || declared.contains(symbol))
        && declared.iter().all(|symbol| distinct.contains(symbol))
        && distinct.iter().all(|symbol| single(*symbol, scoping));
    fits.then_some(Lift {
        param,
        declared,
        leading_var,
    })
}

fn binding_of<'a>(target: AssignmentTarget<'a>, cx: &Cx<'a, '_>) -> Option<BindingPattern<'a>> {
    let AssignmentTarget::AssignmentTargetIdentifier(id) = target else {
        return None;
    };
    Some(BindingPattern::new_binding_identifier(SPAN, id.name, cx))
}

fn binding_pattern<'a>(
    pattern: ArrayAssignmentTarget<'a>,
    cx: &Cx<'a, '_>,
) -> Option<BindingPattern<'a>> {
    let mut elements = AVec::new_in(cx);
    for element in pattern.elements {
        let Some(element) = element else {
            elements.push(None);
            continue;
        };
        let bound = match element {
            AssignmentTargetMaybeDefault::AssignmentTargetWithDefault(it) => {
                let it = it.unbox();
                let left = binding_of(it.binding, cx)?;
                BindingPattern::new_assignment_pattern(SPAN, left, it.init, cx)
            }
            other => binding_of(AssignmentTarget::try_from(other).ok()?, cx)?,
        };
        elements.push(Some(bound));
    }
    let rest = match pattern.rest {
        Some(rest) => {
            let argument = binding_of(rest.unbox().target, cx)?;
            Some(ABox::new_in(
                BindingRestElement::new(SPAN, argument, cx),
                cx,
            ))
        }
        None => None,
    };
    Some(BindingPattern::new_array_pattern(SPAN, elements, rest, cx))
}

pub fn lift<'a>(function: &mut Function<'a>, cx: &Cx<'a, '_>) -> Option<()> {
    let lift = plan(function, cx.scoping())?;
    let body = function.body.as_mut()?;
    let at = usize::from(lift.leading_var);
    let Statement::ExpressionStatement(mut statement) = body.statements.remove(at) else {
        return None;
    };
    let Expression::AssignmentExpression(assignment) = statement.expression.take_in(cx) else {
        return None;
    };
    let AssignmentTarget::ArrayAssignmentTarget(pattern) = assignment.unbox().left else {
        return None;
    };
    let pattern = binding_pattern(pattern.unbox(), cx)?;
    if lift.leading_var && !lift.declared.is_empty() {
        body.statements.remove(0);
    }
    function.params.items.get_mut(lift.param)?.pattern = pattern;
    Some(())
}
