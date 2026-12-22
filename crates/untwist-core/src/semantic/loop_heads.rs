use crate::visit_js::{walk_js, VisitJs};
use oxc_ast::ast::{BindingPattern, ForInStatement, ForStatementLeft, Program};
use oxc_semantic::Scoping;
use oxc_syntax::symbol::SymbolId;
use std::sync::atomic::{AtomicBool, Ordering};

static HEAD_WITH_VALUE_PARSED: AtomicBool = AtomicBool::new(false);

#[derive(Default)]
struct Heads {
    found: bool,
    symbols: Vec<SymbolId>,
}

impl<'a> VisitJs<'a> for Heads {
    fn visit_for_in_statement(&mut self, it: &ForInStatement<'a>) {
        if let ForStatementLeft::VariableDeclaration(declaration) = &it.left {
            for declarator in &declaration.declarations {
                if let (BindingPattern::BindingIdentifier(id), Some(_)) =
                    (&declarator.id, &declarator.init)
                {
                    self.found = true;
                    self.symbols.extend(id.symbol_id.get());
                }
            }
        }
        walk_js::walk_for_in_statement(self, it);
    }
}

fn heads(program: &Program<'_>) -> Heads {
    let mut heads = Heads::default();
    heads.visit_program(program);
    heads
}

pub(crate) fn note_parsed(program: &Program<'_>) {
    if !HEAD_WITH_VALUE_PARSED.load(Ordering::Relaxed) && heads(program).found {
        HEAD_WITH_VALUE_PARSED.store(true, Ordering::Relaxed);
    }
}

pub(super) fn redeclare_heads(program: &Program<'_>, scoping: &mut Scoping) {
    if !HEAD_WITH_VALUE_PARSED.load(Ordering::Relaxed) {
        return;
    }
    for symbol in heads(program).symbols {
        scoping.add_symbol_redeclaration(
            symbol,
            scoping.symbol_flags(symbol),
            scoping.symbol_declaration(symbol),
            scoping.symbol_span(symbol),
        );
    }
}
