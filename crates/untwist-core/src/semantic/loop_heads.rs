use crate::visit_js::{walk_js, VisitJs};
use oxc_ast::ast::{BindingIdentifier, BindingPattern, ForInStatement, ForStatementLeft, Program};
use oxc_semantic::Scoping;
use oxc_syntax::symbol::SymbolId;
use std::sync::atomic::{AtomicBool, Ordering};

mod text;

static HEAD_WITH_VALUE_PARSED: AtomicBool = AtomicBool::new(false);

#[derive(Default)]
struct Heads {
    #[cfg(test)]
    found: bool,
    symbols: Vec<SymbolId>,
}

impl<'a> VisitJs<'a> for Heads {
    crate::hooks!(visit_for_in_statement);

    fn visit_for_in_statement(&mut self, it: &ForInStatement<'a>) {
        let head = valued_head(it);
        #[cfg(test)]
        {
            self.found |= head.is_some();
        }
        self.symbols.extend(head.and_then(|id| id.symbol_id.get()));
        walk_js::walk_for_in_statement(self, it);
    }
}

fn valued_head<'h, 'a>(it: &'h ForInStatement<'a>) -> Option<&'h BindingIdentifier<'a>> {
    let ForStatementLeft::VariableDeclaration(declaration) = &it.left else {
        return None;
    };
    let declarator = declaration.declarations.first()?;
    match (&declarator.id, &declarator.init) {
        (BindingPattern::BindingIdentifier(id), Some(_)) => Some(id),
        _ => None,
    }
}

fn note() {
    HEAD_WITH_VALUE_PARSED.store(true, Ordering::Relaxed);
}

pub(crate) fn note_head(it: &ForInStatement<'_>) {
    if valued_head(it).is_some() {
        note();
    }
}

pub(crate) fn note_text(source: &str) {
    if !HEAD_WITH_VALUE_PARSED.load(Ordering::Relaxed) && text::may_hold_valued_head(source) {
        note();
    }
}

pub(super) fn redeclare(program: &Program<'_>, scoping: &mut Scoping) {
    if !HEAD_WITH_VALUE_PARSED.load(Ordering::Relaxed) {
        return;
    }
    let mut heads = Heads::default();
    heads.visit_program(program);
    for symbol in heads.symbols {
        scoping.add_symbol_redeclaration(
            symbol,
            scoping.symbol_flags(symbol),
            scoping.symbol_declaration(symbol),
            scoping.symbol_span(symbol),
        );
    }
}
