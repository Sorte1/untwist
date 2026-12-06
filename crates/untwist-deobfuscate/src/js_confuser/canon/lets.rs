use oxc_ast::ast::*;
use oxc_ast_visit::{walk, Visit};
use oxc_semantic::Scoping;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::FxHashSet;

struct Reads<'s> {
    scoping: &'s Scoping,
    watched: &'s FxHashSet<SymbolId>,
    hit: bool,
}

impl<'a> Visit<'a> for Reads<'_> {
    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        let symbol = it
            .reference_id
            .get()
            .and_then(|r| self.scoping.get_reference(r).symbol_id());
        if symbol.is_some_and(|s| self.watched.contains(&s)) {
            self.hit = true;
        }
    }
}

fn let_symbols(statement: &Statement<'_>) -> Option<Vec<SymbolId>> {
    let Statement::VariableDeclaration(d) = statement else {
        return None;
    };
    if d.kind != VariableDeclarationKind::Let {
        return None;
    }
    d.declarations
        .iter()
        .map(|declarator| match &declarator.id {
            BindingPattern::BindingIdentifier(id) => id.symbol_id.get(),
            _ => None,
        })
        .collect()
}

pub(super) fn leading_lets(statements: &[Statement<'_>], scoping: &Scoping) -> FxHashSet<SymbolId> {
    let run: Vec<&Statement<'_>> = statements
        .iter()
        .take_while(|s| let_symbols(s).is_some())
        .collect();
    let watched: FxHashSet<SymbolId> = run
        .iter()
        .filter_map(|s| let_symbols(s))
        .flatten()
        .collect();
    let mut reads = Reads {
        scoping,
        watched: &watched,
        hit: false,
    };
    for statement in &run {
        if let Statement::VariableDeclaration(d) = statement {
            for init in d.declarations.iter().filter_map(|d| d.init.as_ref()) {
                walk::walk_expression(&mut reads, init);
            }
        }
    }
    if reads.hit {
        return FxHashSet::default();
    }
    watched
}
