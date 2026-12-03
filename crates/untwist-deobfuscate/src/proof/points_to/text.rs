use oxc_ast::ast::*;
use oxc_ast_visit::{walk_js, VisitJs};
use oxc_syntax::operator::UnaryOperator;
use oxc_syntax::scope::ScopeFlags;

use crate::calls::agnostic::global_text::returns_the_global_object;
use crate::proof::with_parsed_text;

const FUNCTION_HEADS: [&str; 4] = ["function", "async function", "function*", "async function*"];

pub(super) fn inert_text(text: &str, body: bool) -> bool {
    let getter = with_parsed_text(text, returns_the_global_object)
        .flatten()
        .unwrap_or(false);
    forms(text, body).iter().all(|(source, wrapper)| {
        with_parsed_text(source, |program| getter || effect_free(program, *wrapper))
            .is_some_and(|parsed| parsed.unwrap_or(true))
    })
}

fn forms(text: &str, body: bool) -> Vec<(String, bool)> {
    let mut forms = vec![(text.to_string(), false)];
    if body {
        forms.extend(
            FUNCTION_HEADS
                .iter()
                .map(|head| (format!("({head} () {{\n{text}\n}});"), true)),
        );
    }
    forms
}

fn effect_free(program: &Program<'_>, body: bool) -> bool {
    let mut scan = Effects {
        found: false,
        wrapper: body,
    };
    scan.visit_program(program);
    !scan.found
}

struct Effects {
    found: bool,
    wrapper: bool,
}

impl<'a> VisitJs<'a> for Effects {
    fn visit_identifier_reference(&mut self, _it: &IdentifierReference<'a>) {
        self.found = true;
    }

    fn visit_this_expression(&mut self, _it: &ThisExpression) {
        self.found = true;
    }

    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        self.found = true;
        walk_js::walk_call_expression(self, it);
    }

    fn visit_new_expression(&mut self, it: &NewExpression<'a>) {
        self.found = true;
        walk_js::walk_new_expression(self, it);
    }

    fn visit_tagged_template_expression(&mut self, it: &TaggedTemplateExpression<'a>) {
        self.found = true;
        walk_js::walk_tagged_template_expression(self, it);
    }

    fn visit_assignment_expression(&mut self, it: &AssignmentExpression<'a>) {
        self.found = true;
        walk_js::walk_assignment_expression(self, it);
    }

    fn visit_update_expression(&mut self, it: &UpdateExpression<'a>) {
        self.found = true;
        walk_js::walk_update_expression(self, it);
    }

    fn visit_unary_expression(&mut self, it: &UnaryExpression<'a>) {
        self.found |= it.operator == UnaryOperator::Delete;
        walk_js::walk_unary_expression(self, it);
    }

    fn visit_variable_declaration(&mut self, it: &VariableDeclaration<'a>) {
        self.found = true;
        walk_js::walk_variable_declaration(self, it);
    }

    fn visit_function(&mut self, it: &Function<'a>, flags: ScopeFlags) {
        if std::mem::replace(&mut self.wrapper, false) {
            walk_js::walk_function(self, it, flags);
            return;
        }
        self.found = true;
    }

    fn visit_arrow_function_expression(&mut self, _it: &ArrowFunctionExpression<'a>) {
        self.found = true;
    }

    fn visit_class(&mut self, _it: &Class<'a>) {
        self.found = true;
    }

    fn visit_with_statement(&mut self, _it: &WithStatement<'a>) {
        self.found = true;
    }

    fn visit_import_expression(&mut self, _it: &ImportExpression<'a>) {
        self.found = true;
    }

    fn visit_member_expression(&mut self, it: &MemberExpression<'a>) {
        self.found |= !matches!(it, MemberExpression::StaticMemberExpression(_));
        walk_js::walk_member_expression(self, it);
    }
}
