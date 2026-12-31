use oxc_ast::ast::{Expression, Program, Statement};
use oxc_semantic::Scoping;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::FxHashSet;
use untwist_core::ast_util::matcher::call_parts;

use crate::bindings::reference_symbol;
use crate::protection_shape::{is_protection_callback, is_unpolished_protection_function, Roles};
use crate::quiet_lock::{calls_only_its_own_code, never_written};
use crate::self_defending::{
    controller_declaration, emitted_arguments, reference_symbol_of_bare_call, registration,
    shell_statements,
};

pub(crate) struct EarlyProtections<'k> {
    scoping: &'k Scoping,
    protections: FxHashSet<SymbolId>,
    controllers: FxHashSet<SymbolId>,
    guarded: FxHashSet<SymbolId>,
}

impl<'k> EarlyProtections<'k> {
    pub(crate) fn new(program: &Program<'_>, scoping: &'k Scoping) -> Self {
        let protections = program
            .body
            .iter()
            .filter_map(|statement| match statement {
                Statement::FunctionDeclaration(function)
                    if is_unpolished_protection_function(function, scoping) =>
                {
                    function.id.as_ref()?.symbol_id.get()
                }
                _ => None,
            })
            .filter(|symbol| never_written(scoping, *symbol))
            .collect();
        Self {
            scoping,
            protections,
            controllers: FxHashSet::default(),
            guarded: FxHashSet::default(),
        }
    }

    fn is_registration(&self, own: Option<SymbolId>, call: &Expression<'_>) -> bool {
        let Some((callee, arguments)) = call_parts(call.without_parentheses()) else {
            return false;
        };
        let controller = reference_symbol(callee, self.scoping)
            .filter(|symbol| self.controllers.contains(symbol));
        if controller.is_none() || !emitted_arguments(arguments, self.scoping) {
            return false;
        }
        let roles = Roles {
            own,
            controller,
            protections: Some(&self.protections),
            proxies: None,
            arrows: true,
            is_unpolished: true,
        };
        arguments
            .get(1)
            .and_then(|argument| argument.as_expression())
            .is_some_and(|callback| {
                is_protection_callback(callback, roles, self.scoping)
                    || calls_only_its_own_code(callback, self.scoping)
            })
    }

    fn is_immediate_call(&self, statement: &Statement<'_>) -> bool {
        let Statement::ExpressionStatement(expression) = statement else {
            return false;
        };
        let passes_nothing =
            call_parts(&expression.expression).is_some_and(|(_, arguments)| arguments.is_empty());
        passes_nothing
            && registration(statement).is_some_and(|(_, call)| self.is_registration(None, call))
    }

    fn declares_a_guarded_call(&mut self, statement: &Statement<'_>) -> bool {
        let Some((Some(own), call)) = registration(statement) else {
            return false;
        };
        let is_guarded = never_written(self.scoping, own) && self.is_registration(Some(own), call);
        if is_guarded {
            self.guarded.insert(own);
        }
        is_guarded
    }

    pub(crate) fn accepts(&mut self, statement: &Statement<'_>) -> bool {
        if let Some(controller) = controller_declaration(statement) {
            let is_kept = never_written(self.scoping, controller);
            if is_kept {
                self.controllers.insert(controller);
            }
            return is_kept;
        }
        if let Some(callee) = reference_symbol_of_bare_call(statement, self.scoping) {
            return self.guarded.contains(&callee);
        }
        if let Some(inner) = shell_statements(statement) {
            return inner.iter().all(|call| self.is_immediate_call(call));
        }
        self.is_immediate_call(statement) || self.declares_a_guarded_call(statement)
    }
}
