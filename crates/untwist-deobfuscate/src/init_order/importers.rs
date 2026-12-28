use oxc_ast::ast::Program;
use oxc_semantic::Scoping;
use rustc_hash::FxHashSet;
use untwist_core::semantic::importers::called_by_importers;

use super::tables::{some, Sites};
use super::{DeclarationSlot, InitOrder};
use crate::mutants::importer_reads_trusted;

pub(super) fn early_reads(
    program: &Program<'_>,
    scoping: &Scoping,
    sites: &Sites,
) -> Option<FxHashSet<u32>> {
    let named = called_by_importers(&program.body, scoping)?;
    let reads = named
        .into_iter()
        .flat_map(|symbol| sites.of_symbol(symbol))
        .collect();
    Some(reads)
}

impl InitOrder {
    pub(super) fn importers_may_read(&self, declaration: DeclarationSlot, site: u32) -> bool {
        !importer_reads_trusted()
            && self.early_reads.contains(&site)
            && self.list_is_global(declaration.list)
            && self
                .sites
                .get(site)
                .is_some_and(|record| some(record.value).is_some())
    }
}
