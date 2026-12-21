use std::cell::RefCell;

use oxc_allocator::Vec as AVec;
use oxc_ast::ast::*;
use oxc_ast_visit::Visit;
use oxc_semantic::Scoping;
use oxc_span::{GetSpan, Span};
use oxc_syntax::symbol::SymbolFlags;
use rustc_hash::{FxHashMap, FxHashSet};

use crate::bindings::resolved_symbol;
use crate::hooked::Hooks;

const MAX_DEPTH: u32 = 32;

struct List {
    spans: Vec<Span>,
    hoisted: Vec<bool>,
    inert: usize,
}

pub(super) struct Order {
    lists: Vec<List>,
    placed: FxHashMap<Span, (usize, usize)>,
    cases: FxHashSet<Span>,
}

fn hoisted(statement: &Statement<'_>) -> bool {
    match statement {
        Statement::FunctionDeclaration(_) => true,
        Statement::LabeledStatement(labeled) => hoisted(&labeled.body),
        Statement::ExportDeclaration(export) => {
            matches!(export.declaration, Declaration::FunctionDeclaration(_))
        }
        Statement::ExportDefaultDeclaration(export) => matches!(
            export.declaration,
            ExportDefaultDeclarationKind::FunctionDeclaration(_)
        ),
        _ => false,
    }
}

fn inert(expr: &Expression<'_>, depth: u32) -> bool {
    if depth > MAX_DEPTH {
        return false;
    }
    let next = depth + 1;
    match expr.without_parentheses() {
        Expression::NumericLiteral(_)
        | Expression::StringLiteral(_)
        | Expression::BooleanLiteral(_)
        | Expression::NullLiteral(_)
        | Expression::FunctionExpression(_)
        | Expression::ArrowFunctionExpression(_) => true,
        Expression::ArrayExpression(array) => array.elements.is_empty(),
        Expression::ObjectExpression(object) => object.properties.is_empty(),
        Expression::ComputedMemberExpression(member) => {
            !member.optional
                && matches!(member.object.without_parentheses(), Expression::ArrayExpression(array) if array.elements.is_empty())
                && matches!(member.expression, Expression::NumericLiteral(_))
        }
        Expression::SequenceExpression(sequence) => {
            sequence.expressions.iter().all(|e| inert(e, next))
        }
        Expression::LogicalExpression(logical) => {
            inert(&logical.left, next) && inert(&logical.right, next)
        }
        Expression::UnaryExpression(unary) => {
            unary.operator != UnaryOperator::Delete
                && matches!(
                    unary.argument.without_parentheses(),
                    Expression::NumericLiteral(_) | Expression::BooleanLiteral(_)
                )
        }
        _ => false,
    }
}

fn inert_declaration(declaration: &VariableDeclaration<'_>) -> bool {
    declaration.declarations.iter().all(|declarator| {
        matches!(declarator.id, BindingPattern::BindingIdentifier(_))
            && declarator.init.as_ref().is_none_or(|init| inert(init, 0))
    })
}

fn quiet_target(
    target: &IdentifierReference<'_>,
    earlier: &[Statement<'_>],
    scoping: &Scoping,
) -> bool {
    let Some(symbol) = resolved_symbol(target, scoping) else {
        return false;
    };
    let flags = scoping.symbol_flags(symbol);
    if flags.contains(SymbolFlags::ConstVariable) {
        return false;
    }
    if flags.contains(SymbolFlags::FunctionScopedVariable) {
        return true;
    }
    let declared = scoping.symbol_span(symbol);
    flags.contains(SymbolFlags::BlockScopedVariable)
        && earlier.iter().any(|statement| {
            matches!(statement, Statement::VariableDeclaration(_))
                && statement.span().start <= declared.start
                && declared.end <= statement.span().end
        })
}

fn inert_statement(
    statement: &Statement<'_>,
    earlier: &[Statement<'_>],
    scoping: &Scoping,
) -> bool {
    match statement {
        Statement::EmptyStatement(_) | Statement::FunctionDeclaration(_) => true,
        Statement::VariableDeclaration(declaration) => inert_declaration(declaration),
        Statement::ExpressionStatement(statement) => {
            let Expression::AssignmentExpression(assignment) =
                statement.expression.without_parentheses()
            else {
                return false;
            };
            let quiet = matches!(&assignment.left, AssignmentTarget::AssignmentTargetIdentifier(id)
                if quiet_target(id, earlier, scoping));
            assignment.operator == AssignmentOperator::Assign
                && quiet
                && inert(&assignment.right, 0)
        }
        _ => false,
    }
}

impl Order {
    fn record(&mut self, statements: &AVec<'_, Statement<'_>>, scoping: &Scoping) {
        let index = self.lists.len();
        let inert = (0..statements.len())
            .take_while(|&at| inert_statement(&statements[at], &statements[..at], scoping))
            .count();
        for (position, statement) in statements.iter().enumerate() {
            if let Statement::VariableDeclaration(declaration) = statement {
                for declarator in &declaration.declarations {
                    self.placed.insert(declarator.span, (index, position));
                }
            }
        }
        self.lists.push(List {
            spans: statements.iter().map(GetSpan::span).collect(),
            hoisted: statements.iter().map(hoisted).collect(),
            inert,
        });
    }

    fn in_hoisted(list: &List, after: usize, site: Span) -> bool {
        list.spans
            .iter()
            .zip(&list.hoisted)
            .skip(after)
            .any(|(span, hoisted)| *hoisted && span.start <= site.start && site.end <= span.end)
    }

    fn in_case(&self, list: &List) -> bool {
        list.spans
            .first()
            .is_some_and(|first| self.cases.contains(first))
    }

    pub(super) fn initialised(&self, site: Span, declarators: &[Span]) -> bool {
        let mut places = declarators.iter().map(|span| self.placed.get(span));
        let Some(Some(&(list, mut last))) = places.next() else {
            return false;
        };
        for place in places {
            let Some(&(other, position)) = place else {
                return false;
            };
            if other != list {
                return false;
            }
            last = last.max(position);
        }
        let list = &self.lists[list];
        let after = list
            .spans
            .get(last)
            .is_some_and(|span| span.end <= site.start);
        let inside = list.spans[last + 1..]
            .iter()
            .any(|span| span.start <= site.start && site.end <= span.end);
        let quiet_before = list.inert > last && !self.in_case(list);
        after && inside && (quiet_before || !Self::in_hoisted(list, last + 1, site))
    }
}

pub(super) fn order(program: &Program<'_>, scoping: &Scoping) -> Order {
    let mut order = Order {
        lists: Vec::new(),
        placed: FxHashMap::default(),
        cases: FxHashSet::default(),
    };
    let cases = RefCell::new(FxHashSet::default());
    {
        let mut statements = |it: &AVec<'_, Statement<'_>>| order.record(it, scoping);
        let mut statement = |it: &Statement<'_>| {
            if let Statement::SwitchStatement(switch) = it {
                cases.borrow_mut().extend(
                    switch
                        .cases
                        .iter()
                        .filter_map(|case| case.consequent.first().map(GetSpan::span)),
                );
            }
        };
        Hooks {
            statement: Some(&mut statement),
            statements: Some(&mut statements),
            ..Hooks::default()
        }
        .visit_program(program);
    }
    order.cases = cases.into_inner();
    order
}
