use oxc_ast::ast::Program;
use oxc_semantic::Scoping;
use rustc_hash::FxHashSet;
use untwist_core::semantic::importers::called_by_importers;

use super::tables::{some, Sites};
use super::{DeclarationSlot, InitOrder};
use crate::mutants::importer_reads_trusted;

#[derive(PartialEq)]
pub(super) enum EarlyReads {
    Known(FxHashSet<u32>),
    Any,
}

impl Default for EarlyReads {
    fn default() -> Self {
        Self::Known(FxHashSet::default())
    }
}

impl EarlyReads {
    pub(super) fn of(program: &Program<'_>, scoping: &Scoping, sites: &Sites) -> Self {
        called_by_importers(&program.body, scoping).map_or(Self::Any, |named| {
            Self::Known(
                named
                    .into_iter()
                    .flat_map(|symbol| sites.of_symbol(symbol))
                    .collect(),
            )
        })
    }

    fn may_hold(&self, site: u32) -> bool {
        match self {
            Self::Known(sites) => sites.contains(&site),
            Self::Any => true,
        }
    }
}

impl InitOrder {
    pub(super) fn importers_may_read(&self, declaration: DeclarationSlot, site: u32) -> bool {
        !importer_reads_trusted()
            && self.early_reads.may_hold(site)
            && self.list_is_global(declaration.list)
            && self
                .sites
                .get(site)
                .is_some_and(|record| some(record.value).is_some())
    }
}
