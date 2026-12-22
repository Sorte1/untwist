use oxc_ast::ast::*;
use oxc_ast_visit::{walk_js, VisitJs};
use oxc_semantic::Scoping;
use oxc_span::Span;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};
use untwist_core::ast_util::readonly::ObjectUses;
use untwist_core::semantic::is_constant_binding;

struct Alias {
    symbol: SymbolId,
    read: Span,
}

struct AliasSearch<'s> {
    scoping: &'s Scoping,
    objects: &'s FxHashSet<SymbolId>,
    aliases: Vec<Alias>,
    called: FxHashMap<SymbolId, usize>,
}

impl AliasSearch<'_> {
    fn symbol_of(&self, expr: &Expression<'_>) -> Option<(SymbolId, Span)> {
        let Expression::Identifier(id) = expr else {
            return None;
        };
        let reference = self.scoping.get_reference(id.reference_id.get()?);
        Some((reference.symbol_id()?, id.span))
    }

    fn record_callee(&mut self, callee: &Expression<'_>) {
        if let Some((symbol, _)) = self.symbol_of(callee) {
            *self.called.entry(symbol).or_default() += 1;
        }
    }

    fn is_only_called(&self, symbol: SymbolId) -> bool {
        self.scoping.symbol_scope_id(symbol) != self.scoping.root_scope_id()
            && is_constant_binding(self.scoping, symbol)
            && self.called.get(&symbol).copied().unwrap_or_default()
                == self.scoping.get_resolved_reference_ids(symbol).len()
    }
}

impl<'a> VisitJs<'a> for AliasSearch<'_> {
    fn visit_variable_declarator(&mut self, it: &VariableDeclarator<'a>) {
        let read = it.init.as_ref().and_then(|init| self.symbol_of(init));
        if let (BindingPattern::BindingIdentifier(id), Some((object, read))) = (&it.id, read) {
            if let (true, Some(symbol)) = (self.objects.contains(&object), id.symbol_id.get()) {
                self.aliases.push(Alias { symbol, read });
            }
        }
        walk_js::walk_variable_declarator(self, it);
    }

    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        self.record_callee(&it.callee);
        walk_js::walk_call_expression(self, it);
    }

    fn visit_new_expression(&mut self, it: &NewExpression<'a>) {
        self.record_callee(&it.callee);
        walk_js::walk_new_expression(self, it);
    }
}

fn reads_by_called_aliases(
    program: &Program<'_>,
    scoping: &Scoping,
    objects: &FxHashSet<SymbolId>,
) -> FxHashSet<Span> {
    let mut search = AliasSearch {
        scoping,
        objects,
        aliases: Vec::new(),
        called: FxHashMap::default(),
    };
    search.visit_program(program);
    search
        .aliases
        .iter()
        .filter(|alias| search.is_only_called(alias.symbol))
        .map(|alias| alias.read)
        .collect()
}

pub(super) fn forgive_called_aliases(
    program: &Program<'_>,
    scoping: &Scoping,
    uses: &mut FxHashMap<SymbolId, ObjectUses>,
) -> FxHashSet<SymbolId> {
    let objects: FxHashSet<SymbolId> = uses
        .iter()
        .filter(|(_, uses)| uses.opaque > uses.keyed)
        .map(|(symbol, _)| *symbol)
        .collect();
    if objects.is_empty() {
        return objects;
    }
    let inert = reads_by_called_aliases(program, scoping, &objects);
    let mut forgiven = FxHashSet::default();
    for symbol in objects {
        let Some(uses) = uses.get_mut(&symbol) else {
            continue;
        };
        uses.opaque_spans.retain(|span| !inert.contains(span));
        let left = u32::try_from(uses.opaque_spans.len()).unwrap_or(u32::MAX);
        if left < uses.opaque {
            uses.opaque = left;
            forgiven.insert(symbol);
        }
    }
    forgiven
}
