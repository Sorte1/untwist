use oxc_ast::ast::*;
use oxc_syntax::operator::AssignmentOperator;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::FxHashSet;

use super::super::strings::lifted::{inert, rest_symbol};
use super::rewrite::StmtKey;
use super::shape::{assignment, Anchor, Ctx, Machine, Params};
use super::{creates_null_object, declared_symbols, Extra};

fn bare_let(statement: &Statement<'_>) -> bool {
    matches!(statement, Statement::VariableDeclaration(d)
        if d.kind == VariableDeclarationKind::Let
            && d.declarations.iter().all(|d| d.init.is_none() && matches!(d.id, BindingPattern::BindingIdentifier(_))))
}

fn bare_symbols(statements: &[Statement<'_>]) -> Option<FxHashSet<SymbolId>> {
    let mut symbols = FxHashSet::default();
    for statement in statements {
        let Statement::VariableDeclaration(declaration) = statement else {
            return None;
        };
        for declarator in &declaration.declarations {
            let BindingPattern::BindingIdentifier(id) = &declarator.id else {
                return None;
            };
            if !symbols.insert(id.symbol_id.get()?) {
                return None;
            }
        }
    }
    Some(symbols)
}

type Unpack<'k, 'a> = (
    Vec<SymbolId>,
    Option<&'k ObjectExpression<'a>>,
    &'k Expression<'a>,
);

fn lifted_targets<'k, 'a>(cx: &Ctx<'_>, statement: &'k Statement<'a>) -> Option<Unpack<'k, 'a>> {
    let Statement::ExpressionStatement(statement) = statement else {
        return None;
    };
    let Expression::AssignmentExpression(assign) = &statement.expression else {
        return None;
    };
    let AssignmentTarget::ArrayAssignmentTarget(array) = &assign.left else {
        return None;
    };
    if assign.operator != AssignmentOperator::Assign {
        return None;
    }
    let resolve =
        |id: &IdentifierReference<'_>| cx.scoping.get_reference(id.reference_id.get()?).symbol_id();
    let mut symbols = Vec::new();
    let mut defaults = None;
    let last = array.elements.len().checked_sub(1)?;
    for (at, element) in array.elements.iter().enumerate() {
        match element.as_ref()? {
            AssignmentTargetMaybeDefault::AssignmentTargetIdentifier(id) => {
                symbols.push(resolve(id)?)
            }
            AssignmentTargetMaybeDefault::AssignmentTargetWithDefault(it) if at == last => {
                let AssignmentTarget::AssignmentTargetIdentifier(id) = &it.binding else {
                    return None;
                };
                let Expression::ObjectExpression(object) = it.init.without_parentheses() else {
                    return None;
                };
                defaults = Some(&**object);
                symbols.push(resolve(id)?);
            }
            _ => return None,
        }
    }
    if let Some(rest) = &array.rest {
        let AssignmentTarget::AssignmentTargetIdentifier(id) = &rest.target else {
            return None;
        };
        if defaults.is_some() {
            return None;
        }
        symbols.push(resolve(id)?);
    }
    Some((symbols, defaults, &assign.right))
}

pub(super) fn lifted_head(statements: &[Statement<'_>]) -> usize {
    statements.iter().take_while(|s| bare_let(s)).count()
}

pub(super) fn unpacks_into_lets<'k, 'a>(
    cx: &Ctx<'_>,
    statements: &'k [Statement<'a>],
) -> Option<(Unpack<'k, 'a>, usize)> {
    let lets = lifted_head(statements);
    let declared = bare_symbols(&statements[..lets])?;
    let (targets, defaults, source) = lifted_targets(cx, statements.get(lets)?)?;
    let distinct: FxHashSet<SymbolId> = targets.iter().copied().collect();
    (distinct.len() == targets.len() && distinct.iter().all(|s| declared.contains(s)))
        .then_some(((targets, defaults, source), lets + 1))
}

pub(super) fn lifted_params<'k, 'a>(
    cx: &Ctx<'_>,
    function: &'k Function<'a>,
) -> Option<Params<'k, 'a>> {
    let rest = rest_symbol(function)?;
    if !function.params.items.is_empty()
        || function.id.is_some()
        || cx.scoping.get_resolved_reference_ids(rest).len() != 1
    {
        return None;
    }
    let statements = &function.body.as_ref()?.statements;
    let ((targets, defaults, source), used) = unpacks_into_lets(cx, statements)?;
    let symbols: [SymbolId; 4] = targets.try_into().ok()?;
    (cx.is(source, rest)).then_some((symbols, defaults?, used))
}

#[derive(Default)]
struct Seen {
    keys: Vec<StmtKey>,
    extra: Extra,
    last: usize,
    cache_init: bool,
    declared: FxHashSet<SymbolId>,
}

enum Part {
    Anchor,
    Ours(StmtKey),
    Other,
}

fn declared_part(
    declaration: &VariableDeclaration<'_>,
    machine: &Machine,
    seen: &mut Seen,
) -> Option<Part> {
    let mut ours = vec![machine.cache, machine.payload];
    if let Anchor::Assigned(_) = machine.anchor {
        ours.push(machine.dispatcher);
    }
    let symbols = declared_symbols(declaration);
    let is_ours = |s: &Option<SymbolId>| s.is_some_and(|s| ours.contains(&s));
    if symbols.first() == Some(&Some(machine.dispatcher)) && machine.anchor == Anchor::Declared {
        return Some(Part::Anchor);
    }
    if !symbols.iter().any(is_ours) {
        return Some(Part::Other);
    }
    let bare = declaration.declarations.iter().all(|d| d.init.is_none());
    if declaration.kind != VariableDeclarationKind::Let || !bare || !symbols.iter().all(is_ours) {
        return None;
    }
    seen.declared.extend(symbols.iter().flatten());
    Some(Part::Ours(StmtKey::Declares(symbols[0]?)))
}

fn assigned_part(
    cx: &Ctx<'_>,
    expression: &Expression<'_>,
    machine: &Machine,
    seen: &mut Seen,
) -> Option<Part> {
    let Some((symbol, reference, value)) = assignment(cx, expression) else {
        return Some(Part::Other);
    };
    if machine.anchor == Anchor::Assigned(reference) {
        seen.extra.dispatcher.push(reference);
        return Some(Part::Anchor);
    }
    if symbol == machine.cache && !seen.cache_init {
        if !creates_null_object(cx, Some(value)) {
            return None;
        }
        seen.cache_init = true;
        seen.extra.cache.push(reference);
        return Some(Part::Ours(StmtKey::Assigns(reference)));
    }
    let undefined = matches!(value.without_parentheses(), Expression::Identifier(id) if id.name == "undefined")
        && cx.symbol(value).is_none();
    if symbol == machine.payload && undefined && seen.extra.payload.is_empty() {
        seen.extra.payload.push(reference);
        return Some(Part::Ours(StmtKey::Assigns(reference)));
    }
    Some(Part::Other)
}

fn lifted_part(
    cx: &Ctx<'_>,
    statement: &Statement<'_>,
    machine: &Machine,
    seen: &mut Seen,
) -> Option<Part> {
    match statement {
        Statement::VariableDeclaration(declaration) => declared_part(declaration, machine, seen),
        Statement::ExpressionStatement(it) => assigned_part(cx, &it.expression, machine, seen),
        _ => Some(Part::Other),
    }
}

pub(super) fn lifted_declarations(
    cx: &Ctx<'_>,
    statements: &[Statement<'_>],
    machine: &Machine,
) -> Option<(Vec<StmtKey>, Extra)> {
    let mut seen = Seen::default();
    let mut others = Vec::new();
    for (at, statement) in statements.iter().enumerate() {
        match lifted_part(cx, statement, machine, &mut seen)? {
            Part::Anchor => seen.last = seen.last.max(at),
            Part::Ours(key) => {
                seen.last = at;
                seen.keys.push(key);
            }
            Part::Other => others.push(at),
        }
    }
    let quiet = others
        .iter()
        .filter(|at| **at < seen.last)
        .all(|at| inert(&statements[*at], None, cx.scoping));
    let mut needed = vec![machine.cache, machine.payload];
    if let Anchor::Assigned(_) = machine.anchor {
        needed.push(machine.dispatcher);
    }
    let declared = needed.iter().all(|s| seen.declared.contains(s));
    (quiet && declared && seen.cache_init).then_some((seen.keys, seen.extra))
}
