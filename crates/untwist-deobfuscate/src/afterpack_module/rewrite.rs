use oxc_allocator::{TakeIn, Vec as AVec};
use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::FxHashSet;
use untwist_core::pass::Cx;

use super::find::Init;
use crate::bindings::resolved_symbol;

fn declared(declarator: &VariableDeclarator<'_>) -> Option<SymbolId> {
    declarator.id.get_binding_identifier()?.symbol_id.get()
}

fn bare_symbols(body: &[Statement<'_>]) -> FxHashSet<SymbolId> {
    body.iter()
        .filter_map(|statement| match statement {
            Statement::VariableDeclaration(declaration)
                if declaration.kind == VariableDeclarationKind::Var =>
            {
                Some(declaration.declarations.iter())
            }
            _ => None,
        })
        .flatten()
        .filter(|declarator| declarator.init.is_none())
        .filter_map(declared)
        .collect()
}

fn init_body<'a>(
    statement: &mut Statement<'a>,
    block: bool,
    cx: &Cx<'a, '_>,
) -> Option<AVec<'a, Statement<'a>>> {
    let Statement::FunctionDeclaration(function) = statement else {
        return None;
    };
    let body = &mut function.body.as_mut()?.statements;
    if !block {
        let mut taken = body.take_in(cx);
        taken.drain(..2);
        return Some(taken);
    }
    let Some(Statement::IfStatement(guard)) = body.first_mut() else {
        return None;
    };
    let Statement::BlockStatement(inner) = &mut guard.consequent else {
        return None;
    };
    let mut taken = inner.body.take_in(cx);
    taken.drain(..1);
    Some(taken)
}

struct Convert<'s> {
    scoping: &'s Scoping,
    bare: FxHashSet<SymbolId>,
    converted: FxHashSet<SymbolId>,
}

impl Convert<'_> {
    fn target(&self, statement: &Statement<'_>) -> Option<SymbolId> {
        let Statement::ExpressionStatement(statement) = statement else {
            return None;
        };
        let Expression::AssignmentExpression(assignment) = &statement.expression else {
            return None;
        };
        let AssignmentTarget::AssignmentTargetIdentifier(target) = &assignment.left else {
            return None;
        };
        let symbol = resolved_symbol(target, self.scoping)?;
        let fresh = assignment.operator == AssignmentOperator::Assign
            && self.bare.contains(&symbol)
            && !self.converted.contains(&symbol)
            && self.scoping.symbol_redeclarations(symbol).is_empty();
        fresh.then_some(symbol)
    }

    fn statement<'a>(&mut self, statement: Statement<'a>, cx: &Cx<'a, '_>) -> Statement<'a> {
        let Some(symbol) = self.target(&statement) else {
            return statement;
        };
        let Statement::ExpressionStatement(mut expression) = statement else {
            unreachable!()
        };
        let span = expression.span;
        let Expression::AssignmentExpression(mut assignment) = expression.expression.take_in(cx)
        else {
            unreachable!()
        };
        let AssignmentTarget::AssignmentTargetIdentifier(target) = &assignment.left else {
            unreachable!()
        };
        self.converted.insert(symbol);
        let pattern = BindingPattern::new_binding_identifier(target.span, target.name, cx);
        let init = assignment.right.take_in(cx);
        let declarator = VariableDeclarator::new(span, pattern, None, Some(init), false, cx);
        let declarators = AVec::from_array_in([declarator], cx);
        Statement::new_variable_declaration(
            span,
            VariableDeclarationKind::Var,
            declarators,
            false,
            cx,
        )
    }
}

fn without_first_call(statement: &mut Statement<'_>) {
    let function = match statement {
        Statement::FunctionDeclaration(function) => Some(function),
        Statement::ExportDeclaration(export) => match &mut export.declaration {
            Declaration::FunctionDeclaration(function) => Some(function),
            _ => None,
        },
        Statement::ExportDefaultDeclaration(export) => match &mut export.declaration {
            ExportDefaultDeclarationKind::FunctionDeclaration(function) => Some(function),
            _ => None,
        },
        _ => None,
    };
    if let Some(body) = function.and_then(|function| function.body.as_mut()) {
        body.statements.remove(0);
    }
}

fn pruned<'a>(statement: Statement<'a>, gone: &FxHashSet<SymbolId>) -> Option<Statement<'a>> {
    let Statement::VariableDeclaration(mut declaration) = statement else {
        return Some(statement);
    };
    if declaration.kind == VariableDeclarationKind::Var {
        declaration.declarations.retain(|declarator| {
            declarator.init.is_some() || declared(declarator).is_none_or(|s| !gone.contains(&s))
        });
    }
    (!declaration.declarations.is_empty()).then_some(Statement::VariableDeclaration(declaration))
}

pub(super) fn inline<'a>(program: &mut Program<'a>, cx: &Cx<'a, '_>, init: &Init) -> usize {
    let mut convert = Convert {
        scoping: cx.scoping(),
        bare: bare_symbols(&program.body),
        converted: FxHashSet::default(),
    };
    let Some(inner) = init_body(&mut program.body[init.function], init.block, cx) else {
        return 0;
    };
    let inlined: Vec<Statement<'a>> = inner
        .into_iter()
        .map(|statement| convert.statement(statement, cx))
        .collect();
    let mut gone = convert.converted;
    gone.insert(init.flag);
    let mut inlined = Some(inlined);
    let taken = program.body.take_in(cx);
    for (index, mut statement) in taken.into_iter().enumerate() {
        if index == init.function {
            continue;
        }
        if index == init.call {
            program.body.extend(inlined.take().into_iter().flatten());
            continue;
        }
        if init.guarded.contains(&index) {
            without_first_call(&mut statement);
        }
        if let Some(kept) = pruned(statement, &gone) {
            program.body.push(kept);
        }
    }
    1 + init.guarded.len() + gone.len()
}
