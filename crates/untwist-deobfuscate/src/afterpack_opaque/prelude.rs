use std::cell::Cell;

use oxc_ast::ast::*;
use oxc_ast_visit::{walk, Visit};
use oxc_semantic::Scoping;
use oxc_span::Span;
use oxc_syntax::scope::{ScopeFlags, ScopeId};
use oxc_syntax::symbol::{SymbolFlags, SymbolId};
use rustc_hash::{FxHashMap, FxHashSet};
use untwist_eval::fold::Const;

use super::numeric::{Mode, Numeric};
use crate::bindings::resolved_symbol;

#[derive(Clone, Copy)]
pub(super) struct Piece {
    pub(super) span: Span,
    pub(super) defines: SymbolId,
}

pub(super) struct LateInfo {
    pub(super) first: FxHashMap<SymbolId, usize>,
    pub(super) last: usize,
}

pub(super) struct Prelude {
    pub(super) scope: ScopeId,
    pub(super) values: FxHashMap<SymbolId, Const>,
    pub(super) pieces: Vec<Piece>,
    pub(super) statements: Vec<Span>,
    pub(super) late: Option<LateInfo>,
}

enum Step {
    Next,
    Stop,
}

struct Walk<'s> {
    numeric: Numeric<'s>,
    blocked: FxHashSet<SymbolId>,
    pieces: Vec<Piece>,
    statements: Vec<Span>,
}

fn is_inert(init: &Expression<'_>) -> bool {
    matches!(
        init.without_parentheses(),
        Expression::ArrowFunctionExpression(_)
            | Expression::FunctionExpression(_)
            | Expression::StringLiteral(_)
            | Expression::BooleanLiteral(_)
            | Expression::NullLiteral(_)
    )
}

impl Walk<'_> {
    fn usable(&self, symbol: SymbolId) -> bool {
        self.numeric.owns(symbol) && !self.blocked.contains(&symbol)
    }

    fn value(&self, expr: &Expression<'_>) -> Option<Const> {
        let reads_blocked = mentions_any(expr, self.numeric.scoping, &self.blocked);
        (!reads_blocked).then(|| self.numeric.plain(expr)).flatten()
    }

    fn define(&mut self, symbol: SymbolId, value: Const, span: Span) -> Step {
        if span.is_empty() {
            return Step::Stop;
        }
        self.numeric.values.insert(symbol, value);
        self.pieces.push(Piece {
            span,
            defines: symbol,
        });
        Step::Next
    }

    fn declarator(&mut self, kind: VariableDeclarationKind, it: &VariableDeclarator<'_>) -> Step {
        let BindingPattern::BindingIdentifier(id) = &it.id else {
            return Step::Stop;
        };
        let Some(symbol) = id.symbol_id.get().filter(|symbol| self.usable(*symbol)) else {
            return Step::Stop;
        };
        let Some(init) = &it.init else {
            return match kind {
                VariableDeclarationKind::Var => Step::Next,
                _ => Step::Stop,
            };
        };
        if is_inert(init) {
            self.blocked.insert(symbol);
            return Step::Next;
        }
        match self.value(init) {
            Some(value) => self.define(symbol, value, it.span),
            None => Step::Stop,
        }
    }

    fn assignment(&mut self, statement: &ExpressionStatement<'_>) -> Step {
        let Expression::AssignmentExpression(assignment) = &statement.expression else {
            return Step::Stop;
        };
        let AssignmentTarget::AssignmentTargetIdentifier(target) = &assignment.left else {
            return Step::Stop;
        };
        let scoping = self.numeric.scoping;
        let Some(symbol) = resolved_symbol(target, scoping).filter(|symbol| self.usable(*symbol))
        else {
            return Step::Stop;
        };
        let writable = !scoping
            .symbol_flags(symbol)
            .contains(SymbolFlags::ConstVariable)
            && self.numeric.values.contains_key(&symbol);
        if assignment.operator != AssignmentOperator::Assign || !writable {
            return Step::Stop;
        }
        match self.value(&assignment.right) {
            Some(value) => {
                let step = self.define(symbol, value, statement.span);
                if let Step::Next = step {
                    self.statements.push(statement.span);
                }
                step
            }
            None => Step::Stop,
        }
    }

    fn statement(&mut self, statement: &Statement<'_>) -> Step {
        match statement {
            Statement::VariableDeclaration(declaration) => {
                let before = self.pieces.len();
                for declarator in &declaration.declarations {
                    if let Step::Stop = self.declarator(declaration.kind, declarator) {
                        return Step::Stop;
                    }
                }
                if self.pieces.len() - before == declaration.declarations.len() {
                    self.statements.push(declaration.span);
                }
                Step::Next
            }
            Statement::ExpressionStatement(expression) => self.assignment(expression),
            _ => Step::Stop,
        }
    }
}

struct Mentions<'s> {
    scoping: &'s Scoping,
    symbols: &'s FxHashSet<SymbolId>,
    hit: bool,
}

impl<'a> Visit<'a> for Mentions<'_> {
    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        self.hit |= resolved_symbol(it, self.scoping).is_some_and(|s| self.symbols.contains(&s));
    }
}

pub(super) fn mentions_any(
    expr: &Expression<'_>,
    scoping: &Scoping,
    symbols: &FxHashSet<SymbolId>,
) -> bool {
    if symbols.is_empty() {
        return false;
    }
    let mut mentions = Mentions {
        scoping,
        symbols,
        hit: false,
    };
    mentions.visit_expression(expr);
    mentions.hit
}

fn collect(
    statements: &[Statement<'_>],
    scoping: &Scoping,
    scope: ScopeId,
    params: Span,
) -> Option<Prelude> {
    let mut walk = Walk {
        numeric: Numeric {
            scoping,
            scope,
            params,
            values: FxHashMap::default(),
            touched_global: Cell::new(false),
            mode: Mode::Leading,
        },
        blocked: FxHashSet::default(),
        pieces: Vec::new(),
        statements: Vec::new(),
    };
    for statement in statements {
        if let Step::Stop = walk.statement(statement) {
            break;
        }
    }
    let opaque = walk.numeric.touched_global.get() && !walk.pieces.is_empty();
    opaque.then_some(Prelude {
        scope,
        values: walk.numeric.values,
        pieces: walk.pieces,
        statements: walk.statements,
        late: None,
    })
}

struct Collector<'s> {
    scoping: &'s Scoping,
    found: Vec<Prelude>,
}

impl Collector<'_> {
    fn body(&mut self, body: &FunctionBody<'_>, scope: Option<ScopeId>, params: Span) {
        if let Some(prelude) =
            scope.and_then(|scope| collect(&body.statements, self.scoping, scope, params))
        {
            self.found.push(prelude);
        }
    }
}

impl<'a> Visit<'a> for Collector<'_> {
    fn visit_function(&mut self, it: &Function<'a>, flags: ScopeFlags) {
        if let Some(body) = &it.body {
            self.body(body, it.scope_id.get(), it.params.span);
        }
        walk::walk_function(self, it, flags);
    }

    fn visit_arrow_function_expression(&mut self, it: &ArrowFunctionExpression<'a>) {
        if let Some(body) = it.get_function_body() {
            self.body(body, it.scope_id.get(), it.params.span);
        }
        walk::walk_arrow_function_expression(self, it);
    }
}

pub(super) fn find(program: &Program<'_>, scoping: &Scoping) -> Vec<Prelude> {
    let mut collector = Collector {
        scoping,
        found: Vec::new(),
    };
    collector.visit_program(program);
    collector.found
}

pub(super) fn piece_of(pieces: &[Piece], span: Span) -> Option<usize> {
    let after = pieces.partition_point(|piece| piece.span.start <= span.start);
    let index = after.checked_sub(1)?;
    (span.end <= pieces[index].span.end).then_some(index)
}

fn is_bare(statement: &Statement<'_>) -> bool {
    match statement {
        Statement::VariableDeclaration(declaration) => {
            declaration.declarations.iter().all(|declarator| {
                declarator.init.is_none() && declarator.id.get_binding_identifier().is_some()
            })
        }
        Statement::FunctionDeclaration(_) | Statement::EmptyStatement(_) => true,
        _ => false,
    }
}

fn called_scope(statement: &Statement<'_>) -> Option<ScopeId> {
    let Statement::ExpressionStatement(statement) = statement else {
        return None;
    };
    let Expression::CallExpression(call) = statement.expression.without_parentheses() else {
        return None;
    };
    if !call.arguments.is_empty() || call.optional {
        return None;
    }
    match call.callee.without_parentheses() {
        Expression::ArrowFunctionExpression(arrow) => arrow.scope_id.get(),
        _ => None,
    }
}

pub(super) fn runs_first(program: &Program<'_>) -> Option<ScopeId> {
    let first = program.body.iter().find(|statement| !is_bare(statement))?;
    called_scope(first)
}
