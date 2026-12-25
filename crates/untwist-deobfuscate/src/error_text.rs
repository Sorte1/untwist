use oxc_ast::ast::*;
use oxc_ast_visit::{walk, Visit};
use oxc_span::{GetSpan, Span};
use oxc_syntax::scope::ScopeFlags;
use rustc_hash::FxHashSet;

use crate::callable::Callee;
use crate::printed_slot::{destructures, destructures_target};

#[derive(Default)]
pub(crate) struct ErrorText {
    spans: FxHashSet<Span>,
    callable_logicals: FxHashSet<Span>,
}

impl ErrorText {
    pub(crate) fn of(program: &Program<'_>, callee: &Callee<'_>) -> Self {
        Self::scan(program, callee, false, &FxHashSet::default())
    }

    pub(crate) fn of_machinery(
        program: &Program<'_>,
        callee: &Callee<'_>,
        unsafe_lane: bool,
    ) -> Self {
        Self::scan(program, callee, unsafe_lane, &FxHashSet::default())
    }

    pub(crate) fn of_iterables(
        program: &Program<'_>,
        callee: &Callee<'_>,
        unsafe_lane: bool,
        iterables: &FxHashSet<Span>,
    ) -> Self {
        Self::scan(program, callee, unsafe_lane, iterables)
    }

    fn scan(
        program: &Program<'_>,
        callee: &Callee<'_>,
        quoted_machinery: bool,
        iterables: &FxHashSet<Span>,
    ) -> Self {
        let mut scan = Scan {
            callee,
            iterables,
            quoted_machinery,
            printed: 0,
            guarded: FxHashSet::default(),
            spans: FxHashSet::default(),
            callable_logicals: FxHashSet::default(),
        };
        scan.visit_program(program);
        ErrorText {
            spans: scan.spans,
            callable_logicals: scan.callable_logicals,
        }
    }

    pub(crate) fn callable_logicals(&self) -> &FxHashSet<Span> {
        &self.callable_logicals
    }

    pub(crate) fn prints(&self, span: Span) -> bool {
        span.is_empty() || self.spans.contains(&span)
    }
}

struct Scan<'c, 's> {
    callee: &'c Callee<'s>,
    iterables: &'c FxHashSet<Span>,
    quoted_machinery: bool,
    printed: usize,
    guarded: FxHashSet<Span>,
    spans: FxHashSet<Span>,
    callable_logicals: FxHashSet<Span>,
}

fn picked_callee(callee: &Expression<'_>) -> Option<Span> {
    match callee.without_parentheses() {
        Expression::LogicalExpression(logical) => Some(logical.span),
        Expression::SequenceExpression(sequence) if sequence.expressions.len() > 1 => {
            match sequence.expressions.last()?.without_parentheses() {
                Expression::ComputedMemberExpression(member) => Some(member.span),
                _ => None,
            }
        }
        _ => None,
    }
}

fn first_call<'k, 'a>(
    body: &'k Statement<'a>,
    callee: &Callee<'_>,
) -> Option<&'k CallExpression<'a>> {
    let statement = match body {
        Statement::BlockStatement(block) => block.body.first()?,
        other => other,
    };
    let Statement::ExpressionStatement(statement) = statement else {
        return None;
    };
    let value = match statement.expression.without_parentheses() {
        Expression::AssignmentExpression(assignment)
            if matches!(
                assignment.left,
                AssignmentTarget::AssignmentTargetIdentifier(_)
            ) && assignment.operator == AssignmentOperator::Assign =>
        {
            &assignment.right
        }
        other => other,
    };
    match callee.pure_pick(value, 0)?.without_parentheses() {
        Expression::CallExpression(call) if !call.optional => Some(call),
        _ => None,
    }
}

impl<'a> Scan<'_, '_> {
    fn guard(&mut self, test: &Expression<'a>, body: &Statement<'a>) {
        let Some(symbol) = self.callee.typeof_function(test) else {
            return;
        };
        let Some(call) = first_call(body, self.callee) else {
            return;
        };
        if self.callee.picked_symbol(&call.callee) == Some(symbol) {
            self.guarded.insert(call.span);
        }
    }

    fn visit_printed(&mut self, expr: &Expression<'a>) {
        self.printed += 1;
        self.visit_expression(expr);
        self.printed -= 1;
    }

    fn unprinted(&mut self, visit: impl FnOnce(&mut Self)) {
        let outer = std::mem::replace(&mut self.printed, 0);
        visit(self);
        self.printed = outer;
    }

    fn visit_site(&mut self, expr: &Expression<'a>, printed: bool) {
        self.visit_maybe_printed(expr, printed && !self.quoted_machinery);
    }

    fn visit_maybe_printed(&mut self, expr: &Expression<'a>, printed: bool) {
        match printed {
            true => self.visit_printed(expr),
            false => self.visit_expression(expr),
        }
    }
}

impl<'a> Visit<'a> for Scan<'_, '_> {
    fn visit_expression(&mut self, it: &Expression<'a>) {
        if self.printed > 0 {
            self.spans.insert(it.span());
        }
        walk::walk_expression(self, it);
    }

    fn visit_function(&mut self, it: &Function<'a>, flags: ScopeFlags) {
        self.unprinted(|scan| walk::walk_function(scan, it, flags));
    }

    fn visit_arrow_function_expression(&mut self, it: &ArrowFunctionExpression<'a>) {
        self.unprinted(|scan| walk::walk_arrow_function_expression(scan, it));
    }

    fn visit_class(&mut self, it: &Class<'a>) {
        self.unprinted(|scan| walk::walk_class(scan, it));
    }

    fn visit_conditional_expression(&mut self, it: &ConditionalExpression<'a>) {
        self.unprinted(|scan| walk::walk_conditional_expression(scan, it));
    }

    fn visit_object_expression(&mut self, it: &ObjectExpression<'a>) {
        self.unprinted(|scan| walk::walk_object_expression(scan, it));
    }

    fn visit_while_statement(&mut self, it: &WhileStatement<'a>) {
        self.guard(&it.test, &it.body);
        walk::walk_while_statement(self, it);
    }

    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        let callable = self.guarded.contains(&it.span) || self.callee.callable(&it.callee);
        if (callable || self.quoted_machinery) && self.printed == 0 {
            if let Some(span) = picked_callee(&it.callee) {
                self.callable_logicals.insert(span);
            }
        }
        self.visit_site(&it.callee, !callable);
        self.unprinted(|scan| scan.visit_arguments(&it.arguments));
    }

    fn visit_new_expression(&mut self, it: &NewExpression<'a>) {
        self.visit_site(&it.callee, true);
        self.unprinted(|scan| scan.visit_arguments(&it.arguments));
    }

    fn visit_tagged_template_expression(&mut self, it: &TaggedTemplateExpression<'a>) {
        self.visit_printed(&it.tag);
        self.unprinted(|scan| scan.visit_template_literal(&it.quasi));
    }

    fn visit_spread_element(&mut self, it: &SpreadElement<'a>) {
        self.visit_site(&it.argument, !self.iterables.contains(&it.span));
    }

    fn visit_for_of_statement(&mut self, it: &ForOfStatement<'a>) {
        self.visit_for_statement_left(&it.left);
        match it.r#await {
            true => self.visit_printed(&it.right),
            false => self.visit_site(&it.right, true),
        }
        if let Expression::ConditionalExpression(conditional) = it.right.without_parentheses() {
            self.visit_site(&conditional.test, true);
        }
        self.visit_statement(&it.body);
    }

    fn visit_yield_expression(&mut self, it: &YieldExpression<'a>) {
        if let Some(argument) = &it.argument {
            self.visit_maybe_printed(argument, it.delegate);
        }
    }

    fn visit_variable_declarator(&mut self, it: &VariableDeclarator<'a>) {
        self.visit_binding_pattern(&it.id);
        if let Some(init) = &it.init {
            self.visit_site(init, destructures(&it.id));
        }
    }

    fn visit_assignment_pattern(&mut self, it: &AssignmentPattern<'a>) {
        self.visit_binding_pattern(&it.left);
        self.visit_site(&it.right, destructures(&it.left));
    }

    fn visit_formal_parameter(&mut self, it: &FormalParameter<'a>) {
        self.visit_binding_pattern(&it.pattern);
        if let Some(initializer) = &it.initializer {
            self.visit_site(initializer, destructures(&it.pattern));
        }
    }

    fn visit_assignment_expression(&mut self, it: &AssignmentExpression<'a>) {
        self.visit_assignment_target(&it.left);
        self.visit_site(&it.right, destructures_target(&it.left));
    }

    fn visit_assignment_target_with_default(&mut self, it: &AssignmentTargetWithDefault<'a>) {
        self.visit_assignment_target(&it.binding);
        self.visit_site(&it.init, destructures_target(&it.binding));
    }
}
