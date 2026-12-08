use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_span::{GetSpan, Span};
use oxc_syntax::operator::{AssignmentOperator, LogicalOperator};
use oxc_syntax::symbol::{SymbolFlags, SymbolId};
use rustc_hash::FxHashMap;
use untwist_eval::fold::Const;

use super::super::ast::{member, Key};
use super::super::names::Names;
use super::super::refs::{declared_inside, inside, literal_value, Refs};
use super::super::root;
use super::super::templates::{
    at_span, matches_buffer_to_string, matches_moved_assignments, matches_moved_get_global,
};
use super::pairs::{function_symbol, text_of};
use super::sandbox::{outside_symbols, Sandbox};
use crate::pure_calls::literal_data;

const GLOBAL_MARK: &str = "return globalThis";

const MAX_ASSIGNMENT_STATEMENTS: usize = 8;

pub(super) struct LiteralArray {
    pub(super) symbol: SymbolId,
    pub(super) statement: Span,
    pub(super) init: Span,
    pub(super) values: Vec<Const>,
}

fn runs_no_code(statement: &Statement<'_>) -> bool {
    match statement {
        Statement::FunctionDeclaration(_) => true,
        Statement::VariableDeclaration(declaration) => declaration.declarations.iter().all(|d| {
            matches!(d.id, BindingPattern::BindingIdentifier(_))
                && d.init.as_ref().is_none_or(|init| literal_data(init, true))
        }),
        _ => false,
    }
}

pub(super) fn literal_array(
    program: &Program<'_>,
    refs: &Refs<'_>,
    scoping: &Scoping,
) -> Option<LiteralArray> {
    for statement in root::body(program) {
        let Statement::VariableDeclaration(declaration) = statement else {
            if runs_no_code(statement) {
                continue;
            }
            return None;
        };
        let found = match declaration.declarations.as_slice() {
            [declarator] => match (&declarator.id, &declarator.init) {
                (
                    BindingPattern::BindingIdentifier(id),
                    Some(Expression::ArrayExpression(array)),
                ) => id.symbol_id.get().map(|s| (s, array.span)).zip(
                    array
                        .elements
                        .iter()
                        .map(|element| element.as_expression().and_then(literal_value))
                        .collect::<Option<Vec<Const>>>(),
                ),
                _ => None,
            },
            _ => None,
        };
        let Some(((symbol, init), values)) = found else {
            if runs_no_code(statement) {
                continue;
            }
            return None;
        };
        let reads = refs.index_reads.get(&symbol).map_or(0, Vec::len);
        let usable = refs.stable(symbol, scoping) && refs.of(symbol).len() == reads;
        return usable.then_some(LiteralArray {
            symbol,
            statement: statement.span(),
            init,
            values,
        });
    }
    None
}

pub(in crate::js_confuser) fn written_once(
    symbol: SymbolId,
    (refs, scoping): (&Refs<'_>, &Scoping),
    root: oxc_syntax::scope::ScopeId,
) -> Option<Span> {
    let flags = scoping.symbol_flags(symbol);
    if scoping.symbol_scope_id(symbol) != root
        || !flags.contains(SymbolFlags::FunctionScopedVariable)
        || !refs.declared_once(symbol, scoping)
    {
        return None;
    }
    match refs
        .of(symbol)
        .iter()
        .filter(|r| r.write)
        .collect::<Vec<_>>()
        .as_slice()
    {
        [only] => Some(only.span),
        _ => None,
    }
}

fn identifier_symbol(expr: &Expression<'_>, scoping: &Scoping) -> Option<SymbolId> {
    match expr.without_parentheses() {
        Expression::Identifier(id) => scoping.get_reference(id.reference_id.get()?).symbol_id(),
        _ => None,
    }
}

fn assignments<'k, 'a>(
    statement: &'k Statement<'a>,
    helpers: &rustc_hash::FxHashSet<SymbolId>,
    scoping: &Scoping,
) -> Option<Vec<&'k AssignmentExpression<'a>>> {
    let Statement::ExpressionStatement(statement) = statement else {
        return None;
    };
    let parts: Vec<&Expression<'a>> = match &statement.expression {
        Expression::CallExpression(call)
            if identifier_symbol(&call.callee, scoping).is_some_and(|s| helpers.contains(&s)) =>
        {
            call.arguments
                .iter()
                .map(Argument::as_expression)
                .collect::<Option<_>>()?
        }
        Expression::SequenceExpression(sequence) => sequence.expressions.iter().collect(),
        other => vec![other],
    };
    parts
        .into_iter()
        .map(|part| match part {
            Expression::AssignmentExpression(assign)
                if assign.operator == AssignmentOperator::Assign =>
            {
                Some(&**assign)
            }
            _ => None,
        })
        .collect()
}

pub(super) struct Moved {
    pub(super) statements: Vec<Span>,
    pub(super) span: Span,
    pub(super) buffer_to_string: SymbolId,
    pub(super) last_index: usize,
    pub(super) vars: Vec<SymbolId>,
}

struct Prelude<'k, 'a> {
    getter: (SymbolId, Span),
    assigned: FxHashMap<SymbolId, &'k Expression<'a>>,
    buffer_to_string: (SymbolId, Span),
}

fn member_of(expr: &Expression<'_>, object: SymbolId, property: &str, scoping: &Scoping) -> bool {
    matches!(member(expr), Some((target, Key::Str(key)))
        if key == property && identifier_symbol(target, scoping) == Some(object))
}

fn global_object(expr: &Expression<'_>, getter: SymbolId, scoping: &Scoping) -> bool {
    let Expression::LogicalExpression(logical) = expr.without_parentheses() else {
        return false;
    };
    let call = match logical.left.without_parentheses() {
        Expression::CallExpression(call) => call,
        _ => return false,
    };
    let empty = matches!(logical.right.without_parentheses(), Expression::ObjectExpression(o) if o.properties.is_empty());
    logical.operator == LogicalOperator::Or
        && empty
        && call.arguments.is_empty()
        && identifier_symbol(&call.callee, scoping) == Some(getter)
}

fn first_returned<'k, 'a>(function: &'k Function<'a>) -> Option<&'k Expression<'a>> {
    match function.body.as_ref()?.statements.as_slice() {
        [Statement::ReturnStatement(ret)] => match ret.argument.as_ref()?.without_parentheses() {
            Expression::ConditionalExpression(choice) => Some(&choice.consequent),
            _ => None,
        },
        [Statement::IfStatement(choice)] => match &choice.consequent {
            Statement::ReturnStatement(ret) => ret.argument.as_ref(),
            Statement::BlockStatement(block) => match block.body.as_slice() {
                [Statement::ReturnStatement(ret)] => ret.argument.as_ref(),
                _ => None,
            },
            _ => None,
        },
        _ => None,
    }
}

fn text_decoder_parts(function: &Function<'_>, scoping: &Scoping) -> Option<(SymbolId, SymbolId)> {
    let Expression::CallExpression(call) = first_returned(function)?.without_parentheses() else {
        return None;
    };
    let Some((object, Key::Str(method))) = member(&call.callee) else {
        return None;
    };
    let Expression::NewExpression(decoder) = object.without_parentheses() else {
        return None;
    };
    if method != "decode" {
        return None;
    }
    let [Argument::NewExpression(bytes)] = call.arguments.as_slice() else {
        return None;
    };
    Some((
        identifier_symbol(&decoder.callee, scoping)?,
        identifier_symbol(&bytes.callee, scoping)?,
    ))
}

fn decoded_through_ok(
    assigned: &FxHashMap<SymbolId, &Expression<'_>>,
    getter: SymbolId,
    function: &Function<'_>,
    scoping: &Scoping,
) -> bool {
    let Some((decoder, bytes)) = text_decoder_parts(function, scoping) else {
        return false;
    };
    let global = assigned
        .iter()
        .find(|(_, value)| global_object(value, getter, scoping))
        .map(|(symbol, _)| *symbol);
    let Some(global) = global else {
        return false;
    };
    let is = |symbol: SymbolId, property: &str| {
        assigned
            .get(&symbol)
            .is_some_and(|value| member_of(value, global, property, scoping))
    };
    is(decoder, "TextDecoder") && is(bytes, "Uint8Array")
}

pub(in crate::js_confuser) fn declared_bare(program: &Program<'_>, symbol: SymbolId) -> bool {
    root::body(program).iter().any(|statement| {
        let Statement::VariableDeclaration(declaration) = statement else {
            return false;
        };
        declaration.kind == VariableDeclarationKind::Var
            && declaration.declarations.iter().any(|d| {
                d.init.is_none()
                    && matches!(&d.id, BindingPattern::BindingIdentifier(id) if id.symbol_id.get() == Some(symbol))
            })
    })
}

fn closed_to(
    refs: &Refs<'_>,
    scoping: &Scoping,
    region: Span,
    allowed: &dyn Fn(SymbolId) -> bool,
) -> bool {
    refs.all
        .iter()
        .filter(|(r, _)| inside(region, r.span))
        .all(|(r, name)| match r.symbol {
            None => {
                super::super::tokens::FIXED.contains(name)
                    && !untwist_core::semantic::is_foreign_global(name)
            }
            Some(symbol) => declared_inside((refs, scoping), region, symbol) || allowed(symbol),
        })
}

fn buffer_to_string_at<'k, 'a>(
    statement: &'k Statement<'a>,
    names: &Names,
) -> Option<(SymbolId, &'k Function<'a>)> {
    let (buffer, function) = function_symbol(statement)?;
    matches_buffer_to_string(statement, names).then_some((buffer, function))
}

fn run_parts<'k, 'a>(
    run: &'k [Statement<'a>],
    helpers: &rustc_hash::FxHashSet<SymbolId>,
    scoping: &Scoping,
) -> Option<Vec<&'k AssignmentExpression<'a>>> {
    let mut parts = Vec::new();
    for statement in run {
        parts.extend(assignments(statement, helpers, scoping)?);
    }
    Some(parts)
}

pub(super) fn find_moved_prelude(
    program: &Program<'_>,
    (refs, scoping, names): (&Refs<'_>, &Scoping, &Names),
    sandbox: &Sandbox<'_>,
) -> Option<Moved> {
    let body = root::body(program);
    for index in 0..body.len().saturating_sub(2) {
        let Some((getter, _)) = function_symbol(&body[index]) else {
            continue;
        };
        if !text_of(program.source_text, body[index].span()).contains(GLOBAL_MARK) {
            continue;
        }
        let last = body.len().min(index + 2 + MAX_ASSIGNMENT_STATEMENTS);
        let Some(end) = (index + 2..last).find(|at| function_symbol(&body[*at]).is_some()) else {
            continue;
        };
        let Some((buffer, function)) = buffer_to_string_at(&body[end], names) else {
            continue;
        };
        let run = &body[index + 1..end];
        let Some(parts) = run_parts(run, sandbox.helpers, scoping) else {
            continue;
        };
        if !matches_moved_assignments(run, names) {
            continue;
        }
        let mut assigned = FxHashMap::default();
        for part in parts {
            let AssignmentTarget::AssignmentTargetIdentifier(target) = &part.left else {
                return None;
            };
            let symbol = scoping
                .get_reference(target.reference_id.get()?)
                .symbol_id()?;
            if written_once(symbol, (refs, scoping), root::scope(program, scoping))
                != Some(target.span)
            {
                return None;
            }
            if assigned.insert(symbol, &part.right).is_some() {
                return None;
            }
        }
        if !assigned
            .keys()
            .all(|symbol| declared_bare(program, *symbol))
            || !decoded_through_ok(&assigned, getter, function, scoping)
        {
            return None;
        }
        let prelude = Prelude {
            getter: (getter, body[index].span()),
            assigned,
            buffer_to_string: (buffer, body[end].span()),
        };
        return proven(
            program,
            (refs, scoping, names),
            sandbox,
            &prelude,
            (index, end),
        );
    }
    None
}

fn proven(
    program: &Program<'_>,
    (refs, scoping, names): (&Refs<'_>, &Scoping, &Names),
    sandbox: &Sandbox<'_>,
    prelude: &Prelude<'_, '_>,
    (index, end): (usize, usize),
) -> Option<Moved> {
    let body = root::body(program);
    let span = Span::new(body[index].span().start, body[end].span().end);
    let vars: Vec<SymbolId> = prelude.assigned.keys().copied().collect();
    let array = sandbox.array.map(|(symbol, _)| symbol);
    let allowed = |symbol: SymbolId| {
        vars.contains(&symbol)
            || Some(symbol) == array
            || sandbox.helpers.contains(&symbol)
            || symbol == prelude.getter.0
            || symbol == prelude.buffer_to_string.0
    };
    let only_inside = [prelude.getter.0]
        .iter()
        .chain(vars.iter())
        .all(|symbol| refs.of(*symbol).iter().all(|r| inside(span, r.span)));
    if !only_inside || !closed_to(refs, scoping, span, &allowed) {
        return None;
    }
    let (_, getter_span) = prelude.getter;
    let outside = outside_symbols(refs, scoping, (getter_span, None));
    let reads_only = outside
        .iter()
        .all(|s| Some(*s) == array || sandbox.helpers.contains(s));
    let template = at_span(root::body(program), getter_span)
        .is_some_and(|s| matches_moved_get_global(s, names));
    if !reads_only || !template {
        return None;
    }
    Some(Moved {
        statements: body[index..=end].iter().map(GetSpan::span).collect(),
        span,
        buffer_to_string: prelude.buffer_to_string.0,
        last_index: end,
        vars,
    })
}
