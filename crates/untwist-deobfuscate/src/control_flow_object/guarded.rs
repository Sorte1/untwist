use oxc_ast::ast::*;
use oxc_ast_visit::{walk_js, VisitJs};
use oxc_semantic::Scoping;
use untwist_core::machinery_name::is_machinery_name;

use crate::self_defending::is_loose_call_controller;

struct Controllers<'s> {
    scoping: &'s Scoping,
    controller: bool,
    machinery: bool,
}

impl<'a> VisitJs<'a> for Controllers<'_> {
    fn visit_variable_declarator(&mut self, it: &VariableDeclarator<'a>) {
        if self.machinery {
            return;
        }
        self.controller |= is_controller_binding(it, self.scoping);
        walk_js::walk_variable_declarator(self, it);
    }

    fn visit_binding_identifier(&mut self, it: &BindingIdentifier<'a>) {
        self.machinery |= is_machinery_name(it.name.as_str());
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
    untwist_core::semantic::never_rebound(scoping, symbol)
        && is_loose_call_controller(init.without_parentheses())
}

pub(super) fn controller_outlives_decoding(program: &Program<'_>, scoping: &Scoping) -> bool {
    let mut search = Controllers {
        scoping,
        controller: false,
        machinery: false,
    };
    search.visit_program(program);
    search.controller && !search.machinery
}
