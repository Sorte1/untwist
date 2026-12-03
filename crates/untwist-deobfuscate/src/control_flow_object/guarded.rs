use oxc_ast::ast::*;
use oxc_ast_visit::{walk_js, VisitJs};
use oxc_semantic::Scoping;

use crate::self_defending::is_loose_call_controller;

struct Controllers<'s> {
    scoping: &'s Scoping,
    found: bool,
}

impl<'a> VisitJs<'a> for Controllers<'_> {
    fn visit_variable_declarator(&mut self, it: &VariableDeclarator<'a>) {
        if self.found {
            return;
        }
        self.found = is_controller_binding(it, self.scoping);
        walk_js::walk_variable_declarator(self, it);
    }
}

fn is_controller_binding(it: &VariableDeclarator<'_>, scoping: &Scoping) -> bool {
    let BindingPattern::BindingIdentifier(id) = &it.id else {
        return false;
    };
    let Some(symbol) = id.symbol_id.get() else {
        return false;
    };
    let Some(init) = it.init.as_ref() else {
        return false;
    };
    !scoping.symbol_is_mutated(symbol) && is_loose_call_controller(init.without_parentheses())
}

pub(super) fn declares_a_call_controller(program: &Program<'_>, scoping: &Scoping) -> bool {
    let mut controllers = Controllers {
        scoping,
        found: false,
    };
    controllers.visit_program(program);
    controllers.found
}
