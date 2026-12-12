use std::cell::Cell;

use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::FxHashSet;
use untwist_core::ast_util::prop::member_parts;
use untwist_core::visit_js::{walk_js, VisitJs};

use crate::automatic::is_pragma_callee;
use crate::classic::PRAGMA;
use crate::pragma::{declared_binding, react_imports, resolve, Declared, REACT};

thread_local! {
    static GATE_OFF: Cell<bool> = const { Cell::new(false) };
    static WRONG_GATE: Cell<bool> = const { Cell::new(false) };
}

#[doc(hidden)]
pub fn gate_off_for_tests(on: bool) {
    GATE_OFF.with(|off| off.set(on));
}

#[doc(hidden)]
pub fn wrong_gate_for_tests(on: bool) {
    WRONG_GATE.with(|wrong| wrong.set(on));
}

pub(crate) fn gate_off() -> bool {
    GATE_OFF.with(Cell::get)
}

struct Candidate {
    named_react: bool,
    symbol: Option<SymbolId>,
}

struct Scan<'s> {
    scoping: &'s Scoping,
    pragma: bool,
    react: FxHashSet<SymbolId>,
    candidates: Vec<Candidate>,
}

impl Scan<'_> {
    fn candidate(&mut self, callee: &Expression<'_>) {
        let Some((Expression::Identifier(id), name)) = member_parts(callee) else {
            return;
        };
        if name != PRAGMA {
            return;
        }
        self.candidates.push(Candidate {
            named_react: id.name.as_str() == REACT,
            symbol: resolve(id, self.scoping),
        });
    }

    fn bind(&mut self, id: &BindingIdentifier<'_>) {
        if let Some(symbol) = id.symbol_id.get() {
            self.react.insert(symbol);
        }
    }

    fn admits(&self, extended: bool) -> bool {
        self.pragma
            || self.candidates.iter().any(|candidate| {
                candidate.named_react
                    || (extended && candidate.symbol.is_some_and(|s| self.react.contains(&s)))
            })
    }
}

impl<'a> VisitJs<'a> for Scan<'_> {
    untwist_core::hooks!(
        visit_variable_declarator,
        visit_import_declaration,
        visit_call_expression
    );

    fn visit_variable_declarator(&mut self, it: &VariableDeclarator<'a>) {
        if let Some(Declared::React(id)) = declared_binding(it) {
            self.bind(id);
        }
        walk_js::walk_variable_declarator(self, it);
    }

    fn visit_import_declaration(&mut self, it: &ImportDeclaration<'a>) {
        for local in react_imports(it) {
            self.bind(local);
        }
    }

    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        if is_pragma_callee(&it.callee) {
            self.pragma = true;
        } else {
            self.candidate(&it.callee);
        }
        walk_js::walk_call_expression(self, it);
    }
}

pub fn plannable(program: &Program<'_>, scoping: &Scoping, extended: bool) -> bool {
    if WRONG_GATE.with(Cell::get) {
        return false;
    }
    let mut scan = Scan {
        scoping,
        pragma: false,
        react: FxHashSet::default(),
        candidates: Vec::new(),
    };
    scan.visit_program(program);
    scan.admits(extended)
}
