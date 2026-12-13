use oxc_allocator::GetAllocator;
use oxc_allocator::{TakeIn, Vec as AVec};
use oxc_ast::ast::*;
use oxc_ast_visit::Visit;
use oxc_ast_visit::VisitMut;
use oxc_span::{GetSpan, Span, SPAN};
use rustc_hash::{FxHashMap, FxHashSet};
use untwist_core::pass::Cx;

use super::machine::{assignment, Machine, Step};
use super::plan::breaks;
use crate::hooked::{Hooks, HooksMut};

pub(super) struct Rewrite<'c, 'a, 'x> {
    cx: &'c Cx<'a, 'x>,
    plans: FxHashMap<Span, (usize, Vec<Step>)>,
    taken: FxHashSet<String>,
    label: Option<&'a str>,
    changes: usize,
}

fn stripped(mut expr: Expression<'_>) -> Expression<'_> {
    while let Expression::ParenthesizedExpression(paren) = expr {
        expr = paren.unbox().expression;
    }
    expr
}

fn branches(mut value: Expression<'_>, guards: usize) -> Vec<Expression<'_>> {
    let mut out = Vec::new();
    while out.len() < guards {
        match stripped(value) {
            Expression::ConditionalExpression(conditional) => {
                let conditional = conditional.unbox();
                out.push(conditional.consequent);
                value = conditional.alternate;
            }
            other => {
                value = other;
                break;
            }
        }
    }
    out.push(value);
    out
}

fn split(branch: Expression<'_>) -> (Vec<Expression<'_>>, Expression<'_>) {
    let sequence = match stripped(branch) {
        Expression::SequenceExpression(sequence) => sequence,
        other => return (Vec::new(), other),
    };
    let mut expressions: Vec<_> = sequence.unbox().expressions.into_iter().collect();
    let last = expressions.pop().expect("a sequence has a last expression");
    (expressions, stripped(last))
}

fn thrown(value: Expression<'_>) -> Option<Statement<'_>> {
    let Expression::CallExpression(call) = value else {
        return None;
    };
    let Expression::ArrowFunctionExpression(arrow) = stripped(call.unbox().callee) else {
        return None;
    };
    let ArrowFunctionBody::FunctionBody(body) = arrow.unbox().body else {
        return None;
    };
    body.unbox().statements.into_iter().next()
}

fn labels(program: &Program<'_>) -> FxHashSet<String> {
    let mut taken = FxHashSet::default();
    let mut statement = |it: &Statement<'_>| {
        if let Statement::LabeledStatement(labeled) = it {
            taken.insert(labeled.label.name.to_string());
        }
    };
    Hooks {
        statement: Some(&mut statement),
        ..Hooks::default()
    }
    .visit_program(program);
    taken
}

fn assignment_mut<'k, 'a>(body: &'k mut Statement<'a>) -> Option<&'k mut AssignmentExpression<'a>> {
    let statement = match body {
        Statement::BlockStatement(block) => block.body.first_mut()?,
        other => other,
    };
    let Statement::ExpressionStatement(statement) = statement else {
        return None;
    };
    match statement.expression.without_parentheses_mut() {
        Expression::AssignmentExpression(assignment) => Some(assignment),
        _ => None,
    }
}

impl<'c, 'a, 'x> Rewrite<'c, 'a, 'x> {
    pub(super) fn new(cx: &'c Cx<'a, 'x>, machines: Vec<Machine>) -> Self {
        let plans = machines
            .into_iter()
            .map(|machine| (machine.looped, (machine.guards, machine.plan)))
            .collect();
        Rewrite {
            cx,
            plans,
            taken: FxHashSet::default(),
            label: None,
            changes: 0,
        }
    }

    fn planned_loop(&self, looped: &WhileStatement<'a>) -> bool {
        self.plans.contains_key(&looped.span) && assignment(&looped.body).is_some()
    }

    fn planned(&self, statement: &Statement<'a>) -> bool {
        matches!(statement, Statement::WhileStatement(looped) if self.planned_loop(looped))
    }

    fn push_effects(&self, effects: Vec<Expression<'a>>, out: &mut AVec<'a, Statement<'a>>) {
        for effect in effects {
            out.push(Statement::new_expression_statement(
                effect.span(),
                effect,
                self.cx,
            ));
        }
    }

    fn block(&self, steps: Vec<Step>, branches: &mut [Option<Expression<'a>>]) -> Statement<'a> {
        let mut body = AVec::new_in(self.cx);
        self.emit(steps, branches, &mut body);
        Statement::new_block_statement(SPAN, body, self.cx)
    }

    fn emit(
        &self,
        steps: Vec<Step>,
        branches: &mut [Option<Expression<'a>>],
        out: &mut AVec<'a, Statement<'a>>,
    ) {
        for step in steps {
            let index = match &step {
                Step::Run(index) | Step::Throw(index) | Step::Fork { index, .. } => *index,
                Step::Break => {
                    out.extend(self.break_statement());
                    continue;
                }
            };
            let Some(branch) = branches.get_mut(index).and_then(Option::take) else {
                continue;
            };
            let (effects, last) = split(branch);
            self.push_effects(effects, out);
            match step {
                Step::Run(_) | Step::Break => {}
                Step::Throw(_) => out.extend(thrown(last)),
                Step::Fork { then, other, .. } => {
                    let Expression::ConditionalExpression(fork) = last else {
                        continue;
                    };
                    let test = fork.unbox().test;
                    let consequent = self.block(then, branches);
                    let alternate = match other.is_empty() {
                        true => None,
                        false => Some(self.block(other, branches)),
                    };
                    out.push(Statement::new_if_statement(
                        test.span(),
                        test,
                        consequent,
                        alternate,
                        self.cx,
                    ));
                }
            }
        }
    }

    fn unrolled(&mut self, mut looped: WhileStatement<'a>, out: &mut AVec<'a, Statement<'a>>) {
        let (guards, plan) = self.plans.remove(&looped.span).unwrap_or_default();
        let Some(assignment) = assignment_mut(&mut looped.body) else {
            out.push(Statement::new_while_statement(
                looped.span,
                looped.test,
                looped.body,
                self.cx,
            ));
            return;
        };
        let value = assignment.right.take_in(self.cx);
        let mut branches: Vec<Option<Expression<'a>>> =
            branches(value, guards).into_iter().map(Some).collect();
        if !breaks(&plan) {
            self.emit(plan, &mut branches, out);
            self.changes += 1;
            return;
        }
        let label = self.fresh_label();
        self.label = Some(label);
        let body = self.block(plan, &mut branches);
        self.label = None;
        let name = LabelIdentifier::new(SPAN, label, self.cx);
        out.push(Statement::new_labeled_statement(SPAN, name, body, self.cx));
        self.changes += 1;
    }

    fn break_statement(&self) -> Option<Statement<'a>> {
        let name = LabelIdentifier::new(SPAN, self.label?, self.cx);
        Some(Statement::new_break_statement(SPAN, Some(name), self.cx))
    }

    fn fresh_label(&mut self) -> &'a str {
        let mut next = 0u32;
        let name = loop {
            next += 1;
            let candidate = format!("L{next}");
            if !self.taken.contains(&candidate) {
                break candidate;
            }
        };
        self.taken.insert(name.clone());
        self.cx.allocator().alloc_str(&name)
    }
}

impl<'a> Rewrite<'_, 'a, '_> {
    fn statements(&mut self, it: &mut AVec<'a, Statement<'a>>) {
        if !it.iter().any(|statement| self.planned(statement)) {
            return;
        }
        let taken = it.take_in(self.cx);
        for statement in taken {
            match statement {
                Statement::WhileStatement(looped) if self.planned_loop(&looped) => {
                    self.unrolled(looped.unbox(), it);
                }
                other => it.push(other),
            }
        }
    }

    pub(super) fn run(mut self, program: &mut Program<'a>) -> usize {
        self.taken = labels(program);
        let mut statements = |it: &mut AVec<'a, Statement<'a>>| self.statements(it);
        HooksMut {
            statements: Some(&mut statements),
            ..HooksMut::default()
        }
        .visit_program(program);
        self.changes
    }
}
