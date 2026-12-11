mod audit;
mod kinds;
mod ledger;
#[cfg(test)]
mod tests;

use std::hash::{Hash, Hasher};

use rustc_hash::FxHasher;

use super::interest::{ExpressionVariants, StatementVariants};

#[cfg(not(target_arch = "wasm32"))]
pub(crate) use audit::fingerprint;
pub use audit::{audit_skips_for_tests, auditing, skipping, skips_off_for_tests, violation};
pub(crate) use kinds::{bump_all, bump_bindings, generation_of};
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use kinds::{bump_kinds, NodeKind};
pub use kinds::{expression_generation, statement_generation};
pub use ledger::{open, SkipScope};
pub(crate) use ledger::{plan, settle, Plan};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Watch {
    Never,
    Program(Facts),
    Kinds { kinds: KindSet, facts: Facts },
}

impl Watch {
    pub fn facts(self) -> Option<Facts> {
        match self {
            Watch::Never => None,
            Watch::Program(facts) | Watch::Kinds { facts, .. } => Some(facts),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct KindSet {
    pub expressions: ExpressionVariants,
    pub statements: StatementVariants,
}

impl KindSet {
    pub const NONE: KindSet = KindSet {
        expressions: ExpressionVariants::NONE,
        statements: StatementVariants::NONE,
    };

    pub const fn expressions(expressions: ExpressionVariants) -> KindSet {
        KindSet {
            expressions,
            statements: StatementVariants::NONE,
        }
    }

    pub const fn statements(statements: StatementVariants) -> KindSet {
        KindSet {
            expressions: ExpressionVariants::NONE,
            statements,
        }
    }

    pub const fn union(self, other: KindSet) -> KindSet {
        KindSet {
            expressions: self.expressions.union(other.expressions),
            statements: self.statements.union(other.statements),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Facts {
    reads: u8,
    state: u64,
}

impl Facts {
    pub const NONE: Facts = Facts::reading(0);
    pub const DEFER: Facts = Facts::reading(1);
    pub const CODE_TEXT: Facts = Facts::reading(1 << 1);
    pub const ROOM: Facts = Facts::reading(1 << 2);

    const fn reading(reads: u8) -> Facts {
        Facts { reads, state: 0 }
    }

    pub const fn and(self, other: Facts) -> Facts {
        Facts {
            reads: self.reads | other.reads,
            state: self.state ^ other.state.rotate_left(17),
        }
    }

    pub fn with_state(self, state: impl Hash) -> Facts {
        let mut hasher = FxHasher::default();
        self.state.hash(&mut hasher);
        state.hash(&mut hasher);
        Facts {
            reads: self.reads,
            state: hasher.finish(),
        }
    }

    pub const fn reads(self, fact: Facts) -> bool {
        self.reads & fact.reads == fact.reads
    }

    pub const fn state(self) -> u64 {
        self.state
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Carried(Vec<u64>);

impl Carried {
    pub fn new(values: Vec<u64>) -> Self {
        Self(values)
    }

    pub fn values(&self) -> &[u64] {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}
