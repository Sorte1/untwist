use oxc_ast::ast::*;
use oxc_ast_visit::{walk_js, VisitJs};
use oxc_syntax::scope::ScopeFlags;

use super::dispatcher::Lists;
use super::source_facts::Facts;

pub(super) struct Scan<'s, 'a> {
    pub(super) facts: Option<Facts<'s, 'a>>,
    pub(super) lists: Option<Lists<'s>>,
}

impl<'a> VisitJs<'a> for Scan<'_, 'a> {
    fn visit_program(&mut self, it: &Program<'a>) {
        if let Some(lists) = &mut self.lists {
            lists.list(&it.body, true);
        }
        walk_js::walk_program(self, it);
    }

    fn visit_function_body(&mut self, it: &FunctionBody<'a>) {
        if let Some(lists) = &mut self.lists {
            lists.list(&it.statements, false);
        }
        walk_js::walk_function_body(self, it);
    }

    fn visit_function(&mut self, it: &Function<'a>, flags: ScopeFlags) {
        if let Some(facts) = &mut self.facts {
            facts.enter_function(it);
        }
        walk_js::walk_function(self, it, flags);
        if let Some(facts) = &mut self.facts {
            facts.leave();
        }
    }

    fn visit_assignment_expression(&mut self, it: &AssignmentExpression<'a>) {
        walk_js::walk_assignment_target(self, &it.left);
        if let Some(facts) = &mut self.facts {
            facts.assigned(it);
        }
        self.visit_expression(&it.right);
    }

    fn visit_arrow_function_expression(&mut self, it: &ArrowFunctionExpression<'a>) {
        if let Some(facts) = &mut self.facts {
            facts.enter(it.span, &it.params);
        }
        walk_js::walk_arrow_function_expression(self, it);
        if let Some(facts) = &mut self.facts {
            facts.leave();
        }
    }

    fn visit_variable_declarator(&mut self, it: &VariableDeclarator<'a>) {
        if let Some(facts) = &mut self.facts {
            facts.declared(it);
        }
        walk_js::walk_variable_declarator(self, it);
    }

    fn visit_member_expression(&mut self, it: &MemberExpression<'a>) {
        if let Some(facts) = &mut self.facts {
            facts.member(it);
        }
        walk_js::walk_member_expression(self, it);
    }

    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        if let Some(facts) = &mut self.facts {
            facts.called(it);
        }
        walk_js::walk_call_expression(self, it);
    }

    fn visit_new_expression(&mut self, it: &NewExpression<'a>) {
        if let Some(facts) = &mut self.facts {
            facts.constructed(it);
        }
        walk_js::walk_new_expression(self, it);
    }

    fn visit_binary_expression(&mut self, it: &BinaryExpression<'a>) {
        if let Some(facts) = &mut self.facts {
            facts.combined(it);
        }
        walk_js::walk_binary_expression(self, it);
    }

    fn visit_template_literal(&mut self, it: &TemplateLiteral<'a>) {
        if let Some(facts) = &mut self.facts {
            facts.templated(it);
        }
        walk_js::walk_template_literal(self, it);
    }

    fn visit_switch_statement(&mut self, it: &SwitchStatement<'a>) {
        if let Some(facts) = &mut self.facts {
            facts.switched(it);
        }
        walk_js::walk_switch_statement(self, it);
    }
}
