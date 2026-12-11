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
        let mut scan = Scan {
            callee,
            printed: 0,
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
    printed: usize,
    spans: FxHashSet<Span>,
    callable_logicals: FxHashSet<Span>,
}

impl<'a> Scan<'_, '_> {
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

    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        let callable = self.callee.callable(&it.callee);
        if let Expression::LogicalExpression(logical) = it.callee.without_parentheses() {
            if callable && self.printed == 0 {
                self.callable_logicals.insert(logical.span);
            }
        }
        self.visit_maybe_printed(&it.callee, !callable);
        self.unprinted(|scan| scan.visit_arguments(&it.arguments));
    }

    fn visit_new_expression(&mut self, it: &NewExpression<'a>) {
        self.visit_printed(&it.callee);
        self.unprinted(|scan| scan.visit_arguments(&it.arguments));
    }

    fn visit_tagged_template_expression(&mut self, it: &TaggedTemplateExpression<'a>) {
        self.visit_printed(&it.tag);
        self.unprinted(|scan| scan.visit_template_literal(&it.quasi));
    }

    fn visit_spread_element(&mut self, it: &SpreadElement<'a>) {
        self.visit_printed(&it.argument);
    }

    fn visit_for_of_statement(&mut self, it: &ForOfStatement<'a>) {
        self.visit_for_statement_left(&it.left);
        self.visit_printed(&it.right);
        if let Expression::ConditionalExpression(conditional) = it.right.without_parentheses() {
            self.visit_printed(&conditional.test);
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
            self.visit_maybe_printed(init, destructures(&it.id));
        }
    }

    fn visit_assignment_pattern(&mut self, it: &AssignmentPattern<'a>) {
        self.visit_binding_pattern(&it.left);
        self.visit_maybe_printed(&it.right, destructures(&it.left));
    }

    fn visit_formal_parameter(&mut self, it: &FormalParameter<'a>) {
        self.visit_binding_pattern(&it.pattern);
        if let Some(initializer) = &it.initializer {
            self.visit_maybe_printed(initializer, destructures(&it.pattern));
        }
    }

    fn visit_assignment_expression(&mut self, it: &AssignmentExpression<'a>) {
        self.visit_assignment_target(&it.left);
        self.visit_maybe_printed(&it.right, destructures_target(&it.left));
    }

    fn visit_assignment_target_with_default(&mut self, it: &AssignmentTargetWithDefault<'a>) {
        self.visit_assignment_target(&it.binding);
        self.visit_maybe_printed(&it.init, destructures_target(&it.binding));
    }
}
