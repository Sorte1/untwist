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
    inert: usize,
}

pub(super) struct Order {
    lists: Vec<List>,
    placed: FxHashMap<Span, (usize, usize)>,
    functions: Vec<Span>,
    cases: FxHashSet<Span>,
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
            inert,
        });
    }

    fn nested(&self, list: &List, site: Span) -> bool {
        let Some(first) = list.spans.first() else {
            return true;
        };
        self.functions.iter().any(|function| {
            first.start <= function.start
                && function.start <= site.start
                && site.end <= function.end
        })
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
        after && inside && (quiet_before || !self.nested(list, site))
    }
}

pub(super) fn order(program: &Program<'_>, scoping: &Scoping) -> Order {
    let mut order = Order {
        lists: Vec::new(),
        placed: FxHashMap::default(),
        functions: Vec::new(),
        cases: FxHashSet::default(),
    };
    let functions = RefCell::new(Vec::new());
    let cases = RefCell::new(FxHashSet::default());
    {
        let mut statements = |it: &AVec<'_, Statement<'_>>| order.record(it, scoping);
        let mut function = |it: &Function<'_>| {
            functions.borrow_mut().push(it.span);
            true
        };
        let mut arrow = |it: &ArrowFunctionExpression<'_>| {
            functions.borrow_mut().push(it.span);
            true
        };
        let mut class = |it: &Class<'_>| {
            functions.borrow_mut().push(it.span);
            true
        };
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
            function: Some(&mut function),
            arrow: Some(&mut arrow),
            class: Some(&mut class),
            ..Hooks::default()
        }
        .visit_program(program);
    }
    order.functions = functions.into_inner();
    order.cases = cases.into_inner();
    order
}
