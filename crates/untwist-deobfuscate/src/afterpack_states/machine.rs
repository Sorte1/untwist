use oxc_allocator::Vec as AVec;
use oxc_ast::ast::*;
use oxc_ast_visit::Visit;
use oxc_semantic::Scoping;
use oxc_span::Span;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};

use crate::bindings::resolved_symbol;
use crate::hooked::Hooks;

const MAX_BRANCHES: usize = 256;

pub(super) struct Machine {
    pub(super) looped: Span,
    pub(super) guards: usize,
    pub(super) plan: Vec<Step>,
}

pub(super) use super::plan::Step;
use super::plan::{plan, Next};

pub(super) struct Chain {
    pub(super) guards: Vec<(i32, i32)>,
    pub(super) nexts: Vec<Next>,
}

fn int(expr: &Expression<'_>) -> Option<i32> {
    let Expression::NumericLiteral(literal) = expr.without_parentheses() else {
        return None;
    };
    let value = literal.value;
    let whole = value.fract() == 0.0 && (0.0..=f64::from(i32::MAX)).contains(&value);
    whole.then_some(value as i32)
}

fn read(expr: &Expression<'_>, scoping: &Scoping) -> Option<(SymbolId, i32)> {
    match expr.without_parentheses() {
        Expression::Identifier(id) => Some((resolved_symbol(id, scoping)?, 0)),
        Expression::BinaryExpression(binary) if binary.operator == BinaryOperator::BitwiseXOR => {
            let Expression::Identifier(id) = binary.left.without_parentheses() else {
                return None;
            };
            Some((resolved_symbol(id, scoping)?, int(&binary.right)?))
        }
        _ => None,
    }
}

fn compared(
    expr: &Expression<'_>,
    operator: BinaryOperator,
    scoping: &Scoping,
) -> Option<(SymbolId, i32, i32)> {
    let Expression::BinaryExpression(binary) = expr.without_parentheses() else {
        return None;
    };
    if binary.operator != operator {
        return None;
    }
    let (symbol, mask) = read(&binary.left, scoping)?;
    Some((symbol, mask, int(&binary.right)?))
}

pub(super) fn assignment<'k, 'a>(body: &'k Statement<'a>) -> Option<&'k AssignmentExpression<'a>> {
    let statement = match body {
        Statement::BlockStatement(block) => match block.body.as_slice() {
            [only] => only,
            _ => return None,
        },
        other => other,
    };
    let Statement::ExpressionStatement(statement) = statement else {
        return None;
    };
    let Expression::AssignmentExpression(assignment) = statement.expression.without_parentheses()
    else {
        return None;
    };
    (assignment.operator == AssignmentOperator::Assign).then_some(assignment)
}

pub(super) fn last<'k, 'a>(branch: &'k Expression<'a>) -> &'k Expression<'a> {
    match branch.without_parentheses() {
        Expression::SequenceExpression(sequence) => sequence
            .expressions
            .last()
            .map_or(branch, |expr| expr.without_parentheses()),
        other => other,
    }
}

pub(super) fn thrown<'k, 'a>(expr: &'k Expression<'a>) -> Option<&'k Expression<'a>> {
    let Expression::CallExpression(call) = expr.without_parentheses() else {
        return None;
    };
    let Expression::ArrowFunctionExpression(arrow) = call.callee.without_parentheses() else {
        return None;
    };
    if call.optional || !call.arguments.is_empty() || arrow.r#async {
        return None;
    }
    if !arrow.params.items.is_empty() || arrow.params.rest.is_some() {
        return None;
    }
    let ArrowFunctionBody::FunctionBody(body) = &arrow.body else {
        return None;
    };
    if !body.directives.is_empty() {
        return None;
    }
    match body.statements.as_slice() {
        [Statement::ThrowStatement(throw)] => Some(&throw.argument),
        _ => None,
    }
}

fn next(branch: &Expression<'_>) -> Option<Next> {
    let value = last(branch);
    if let Some(state) = int(value) {
        return Some(Next::Goto(state));
    }
    if thrown(value).is_some() {
        return Some(Next::Throw);
    }
    let Expression::ConditionalExpression(fork) = value else {
        return None;
    };
    Some(Next::Fork(int(&fork.consequent)?, int(&fork.alternate)?))
}

fn chain(value: &Expression<'_>, symbol: SymbolId, scoping: &Scoping) -> Option<Chain> {
    let mut guards = Vec::new();
    let mut nexts = Vec::new();
    let mut current = value.without_parentheses();
    while let Expression::ConditionalExpression(conditional) = current {
        let Some((read, mask, key)) =
            compared(&conditional.test, BinaryOperator::StrictEquality, scoping)
        else {
            break;
        };
        if read != symbol || guards.len() == MAX_BRANCHES {
            return None;
        }
        guards.push((mask, key));
        nexts.push(next(&conditional.consequent)?);
        current = conditional.alternate.without_parentheses();
    }
    nexts.push(next(current)?);
    Some(Chain { guards, nexts })
}

fn initial(statements: &[Statement<'_>], symbol: SymbolId) -> Option<i32> {
    for statement in statements.iter().rev() {
        let Statement::VariableDeclaration(declaration) = statement else {
            return None;
        };
        if declaration.kind == VariableDeclarationKind::Const {
            return None;
        }
        if declaration.declarations.iter().all(|d| d.init.is_none()) {
            continue;
        }
        let [only] = declaration.declarations.as_slice() else {
            return None;
        };
        let BindingPattern::BindingIdentifier(id) = &only.id else {
            return None;
        };
        if id.symbol_id.get() != Some(symbol) {
            return None;
        }
        return int(only.init.as_ref()?);
    }
    None
}

pub(super) fn candidate(statement: &Statement<'_>) -> bool {
    let Statement::WhileStatement(looped) = statement else {
        return false;
    };
    let Expression::BinaryExpression(test) = looped.test.without_parentheses() else {
        return false;
    };
    test.operator == BinaryOperator::StrictInequality
        && matches!(
            test.right.without_parentheses(),
            Expression::NumericLiteral(_)
        )
        && assignment(&looped.body).is_some()
}

fn machine(
    statements: &[Statement<'_>],
    index: usize,
    scoping: &Scoping,
    parameters: &FxHashSet<SymbolId>,
) -> Option<Machine> {
    let Statement::WhileStatement(looped) = &statements[index] else {
        return None;
    };
    let (symbol, end_mask, end) =
        compared(&looped.test, BinaryOperator::StrictInequality, scoping)?;
    let assignment = assignment(&looped.body)?;
    let AssignmentTarget::AssignmentTargetIdentifier(target) = &assignment.left else {
        return None;
    };
    if resolved_symbol(target, scoping) != Some(symbol) {
        return None;
    }
    if scoping.symbol_scope_id(symbol) == scoping.root_scope_id() || parameters.contains(&symbol) {
        return None;
    }
    let chain = chain(&assignment.right, symbol, scoping)?;
    if scoping.get_resolved_reference_ids(symbol).len() != chain.guards.len() + 2 {
        return None;
    }
    let init = initial(&statements[..index], symbol)?;
    let plan = plan(init, (end_mask, end), &chain)?;
    Some(Machine {
        looped: looped.span,
        guards: chain.guards.len(),
        plan,
    })
}

fn parameters(program: &Program<'_>) -> FxHashSet<SymbolId> {
    let mut found = FxHashSet::default();
    let mut function = |it: &Function<'_>| {
        for item in &it.params.items {
            if let BindingPattern::BindingIdentifier(id) = &item.pattern {
                found.extend(id.symbol_id.get());
            }
        }
        true
    };
    Hooks {
        function: Some(&mut function),
        ..Hooks::default()
    }
    .visit_program(program);
    found
}

fn unique(machines: Vec<Machine>) -> Vec<Machine> {
    let mut seen: FxHashMap<Span, usize> = FxHashMap::default();
    for machine in &machines {
        *seen.entry(machine.looped).or_default() += 1;
    }
    machines
        .into_iter()
        .filter(|machine| seen.get(&machine.looped) == Some(&1))
        .collect()
}

pub(super) fn find(program: &Program<'_>, scoping: &Scoping) -> Vec<Machine> {
    let parameters = parameters(program);
    let mut machines = Vec::new();
    let mut statements = |it: &AVec<'_, Statement<'_>>| {
        for index in 0..it.len() {
            if candidate(&it[index]) {
                if let Some(machine) = machine(it, index, scoping, &parameters) {
                    machines.push(machine);
                }
            }
        }
    };
    Hooks {
        statements: Some(&mut statements),
        ..Hooks::default()
    }
    .visit_program(program);
    unique(machines)
}
