use oxc_ast::ast::*;
use oxc_ast_visit::{walk_js, VisitJs};
use oxc_semantic::Scoping;
use oxc_span::Span;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};
use untwist_core::ast_util::readonly::{scan_symbol_uses, ObjectUses, PropRead};
use untwist_core::semantic::is_constant_binding;

use super::writes::Writes;
use super::Declared;
use crate::init_order::{reads_are_initialised, InitOrder};

pub(super) struct Alias {
    pub(super) symbol: SymbolId,
    pub(super) object: SymbolId,
    statement: Span,
    pub(super) read: Span,
    is_alone: bool,
}

pub(super) struct AliasSearch<'s> {
    scoping: &'s Scoping,
    objects: &'s FxHashSet<SymbolId>,
    pub(super) aliases: Vec<Alias>,
    pub(super) callees: FxHashSet<Span>,
    pub(super) values: FxHashSet<Span>,
    writes: Option<&'s Writes<'s>>,
}

impl AliasSearch<'_> {
    fn symbol_of(&self, id: &IdentifierReference<'_>) -> Option<SymbolId> {
        self.scoping
            .get_reference(id.reference_id.get()?)
            .symbol_id()
    }

    fn alias_of(&self, it: &VariableDeclarator<'_>, declaration: (Span, bool)) -> Option<Alias> {
        let BindingPattern::BindingIdentifier(id) = &it.id else {
            return None;
        };
        let Some(Expression::Identifier(init)) = &it.init else {
            return None;
        };
        let object = self.symbol_of(init)?;
        let symbol = id.symbol_id.get()?;
        let is_fixed = self.scoping.symbol_scope_id(symbol) != self.scoping.root_scope_id()
            && (is_constant_binding(self.scoping, symbol)
                || self
                    .writes
                    .is_some_and(|writes| writes.cover_every_rebinding(symbol)));
        (is_fixed && self.objects.contains(&object)).then_some(Alias {
            symbol,
            object,
            statement: declaration.0,
            read: init.span,
            is_alone: declaration.1,
        })
    }

    fn record_callee(&mut self, callee: &Expression<'_>) {
        if let Expression::Identifier(id) = callee {
            self.callees.insert(id.span);
        }
    }
}

impl<'a> VisitJs<'a> for AliasSearch<'_> {
    fn visit_expression(&mut self, it: &Expression<'a>) {
        if let (true, Expression::Identifier(id)) = (self.writes.is_some(), it) {
            self.values.insert(id.span);
        }
        walk_js::walk_expression(self, it);
    }

    fn visit_variable_declaration(&mut self, it: &VariableDeclaration<'a>) {
        let declaration = (it.span, it.declarations.len() == 1);
        for declarator in &it.declarations {
            if let Some(alias) = self.alias_of(declarator, declaration) {
                self.aliases.push(alias);
            }
        }
        walk_js::walk_variable_declaration(self, it);
    }

    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        if !it.optional {
            self.record_callee(&it.callee);
        }
        walk_js::walk_call_expression(self, it);
    }

    fn visit_new_expression(&mut self, it: &NewExpression<'a>) {
        self.record_callee(&it.callee);
        walk_js::walk_new_expression(self, it);
    }
}

pub(super) struct AliasRead {
    pub(super) declared: Declared,
    pub(super) uses: ObjectUses,
    source: PropRead,
    pub(super) object: (SymbolId, Span),
}

impl AliasRead {
    pub(super) fn is_set_after_its_object(&self, order: &InitOrder) -> bool {
        reads_are_initialised(std::slice::from_ref(&self.source), self.object.1, order).is_ok()
    }
}

#[derive(Default)]
pub(super) struct Forgiven {
    pub(super) kept: FxHashSet<SymbolId>,
    pub(super) aliases: Vec<AliasRead>,
}

fn reads_only_own_keys(declared: &Declared, uses: &ObjectUses) -> bool {
    uses.writes == 0 && super::undefined_property(declared, &uses.reads).is_none()
}

fn forgive(uses: &mut ObjectUses, harmless: impl Fn(&Span) -> bool) -> bool {
    uses.opaque_spans.retain(|span| !harmless(span));
    let left = u32::try_from(uses.opaque_spans.len()).unwrap_or(u32::MAX);
    let changed = left < uses.opaque;
    uses.opaque = left;
    changed
}

fn search_aliases<'s>(
    program: &Program<'_>,
    scoping: &'s Scoping,
    objects: &'s FxHashSet<SymbolId>,
    writes: Option<&'s Writes<'s>>,
) -> AliasSearch<'s> {
    let mut search = AliasSearch {
        values: FxHashSet::default(),
        writes,
        scoping,
        objects,
        aliases: Vec::new(),
        callees: FxHashSet::default(),
    };
    search.visit_program(program);
    search
}

pub(super) fn search_aliases_and_values<'s>(
    program: &Program<'_>,
    scoping: &'s Scoping,
    objects: &'s FxHashSet<SymbolId>,
    writes: &'s Writes<'s>,
) -> AliasSearch<'s> {
    search_aliases(program, scoping, objects, Some(writes))
}

fn inert_aliases(
    program: &Program<'_>,
    search: &mut AliasSearch<'_>,
    declared: &FxHashMap<SymbolId, &Declared>,
) -> Vec<(Alias, ObjectUses)> {
    let aliases = std::mem::take(&mut search.aliases);
    let symbols: FxHashSet<SymbolId> = aliases.iter().map(|alias| alias.symbol).collect();
    if symbols.is_empty() {
        return Vec::new();
    }
    let mut scanned = scan_symbol_uses(program, search.scoping, &symbols);
    aliases
        .into_iter()
        .filter_map(|alias| {
            let uses = scanned.uses.remove(&alias.symbol)?;
            let only_called = uses
                .opaque_spans
                .iter()
                .all(|span| search.callees.contains(span));
            let is_inert = only_called && reads_only_own_keys(declared.get(&alias.object)?, &uses);
            is_inert.then_some((alias, uses))
        })
        .collect()
}

fn alias_read(alias: Alias, mut uses: ObjectUses, object: &Declared) -> Option<AliasRead> {
    if !alias.is_alone || uses.reads.is_empty() {
        return None;
    }
    forgive(&mut uses, |_| true);
    Some(AliasRead {
        declared: Declared {
            statement: alias.statement,
            symbol: alias.symbol,
            value_spans: object.value_spans.clone(),
        },
        uses,
        source: PropRead {
            member_span: alias.read,
            object_span: alias.read,
            name: String::new(),
        },
        object: (object.symbol, object.statement),
    })
}

pub(super) fn forgive_called_aliases(
    program: &Program<'_>,
    scoping: &Scoping,
    candidates: &[Declared],
    uses: &mut FxHashMap<SymbolId, ObjectUses>,
) -> Forgiven {
    let objects: FxHashSet<SymbolId> = uses
        .iter()
        .filter(|(_, uses)| uses.opaque > uses.keyed)
        .map(|(symbol, _)| *symbol)
        .collect();
    if objects.is_empty() {
        return Forgiven::default();
    }
    let declared: FxHashMap<SymbolId, &Declared> = candidates
        .iter()
        .map(|declared| (declared.symbol, declared))
        .collect();
    let mut search = search_aliases(program, scoping, &objects, None);
    let inert = inert_aliases(program, &mut search, &declared);
    let sources: FxHashSet<Span> = inert.iter().map(|(alias, _)| alias.read).collect();
    let callees = search.callees;
    let mut forgiven = Forgiven::default();
    let mut clean: FxHashSet<SymbolId> = FxHashSet::default();
    for symbol in objects.iter().copied() {
        let (Some(uses), Some(declared)) = (uses.get_mut(&symbol), declared.get(&symbol)) else {
            continue;
        };
        if forgive(uses, |span| {
            sources.contains(span) || callees.contains(span)
        }) {
            forgiven.kept.insert(symbol);
        }
        if uses.opaque == 0 && reads_only_own_keys(declared, uses) {
            clean.insert(symbol);
        }
    }
    for (alias, uses) in inert {
        let Some(object) = declared
            .get(&alias.object)
            .filter(|_| clean.contains(&alias.object))
        else {
            continue;
        };
        if uses.opaque > 0 {
            forgiven.kept.insert(alias.symbol);
        }
        forgiven.aliases.extend(alias_read(alias, uses, object));
    }
    forgiven
}
