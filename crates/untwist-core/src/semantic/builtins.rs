use oxc_ast::ast::Program;

use crate::pass::Cx;
use crate::semantic::has_module_syntax;

mod scan;

pub use scan::{
    audit_scans_for_tests, const_global_aliases, declares_a_builtin, global_object_keeps_its_names,
    intact, scan, scan_beside_scripts, scan_outside, scan_outside_with_regexp_statics,
    scan_with_unknown_keys_plain, WindowFlow,
};
#[cfg(feature = "test-hooks")]
pub use scan::{take_built_facts_for_tests, wrong_numeric_shapes_for_tests};

use oxc_semantic::Scoping;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Builtins {
    Unknown,
    Intact,
    Aliased,
    Written,
}

impl Builtins {
    pub fn allows_safe(self, unsafe_transforms: bool) -> bool {
        self == Builtins::Intact || (unsafe_transforms && self == Builtins::Aliased)
    }

    pub fn allows_unsafe(self) -> bool {
        matches!(self, Builtins::Intact | Builtins::Aliased)
    }
}

pub type Members = (&'static str, bool, &'static [&'static str]);

#[derive(Clone, Copy, Debug)]
pub struct Reliance {
    pub roots: &'static [&'static str],
    pub members: &'static [Members],
}

impl Reliance {
    pub fn covers(&self, root: &str, on_prototype: bool, key: Option<&str>) -> bool {
        let Some(key) = key else {
            return true;
        };
        match self
            .members
            .iter()
            .find(|(owner, prototype, _)| *owner == root && *prototype == on_prototype)
        {
            Some((_, _, keys)) => keys.contains(&key),
            None => true,
        }
    }
}

pub fn patched_by_another_input(reliance: &Reliance) -> bool {
    crate::semantic::every_global_foreign()
        || reliance
            .roots
            .iter()
            .any(|root| crate::semantic::is_foreign_global(root))
}

pub fn unpatched_in_every_input(
    program: &Program<'_>,
    scoping: &Scoping,
    reliance: &Reliance,
) -> bool {
    !patched_by_another_input(reliance)
        && scan(
            program,
            scoping,
            has_module_syntax(program),
            false,
            reliance,
        )
        .verdict
            == Builtins::Intact
}

pub fn patch_is_seen(program: &Program<'_>, scoping: &Scoping, reliance: &Reliance) -> bool {
    let module = has_module_syntax(program);
    patched_by_another_input(reliance)
        || scan_with_unknown_keys_plain(program, scoping, module, reliance) == Builtins::Written
}

pub struct Scanned {
    pub verdict: Builtins,
    pub promise_written: bool,
}

pub struct Unpatched {
    reliance: &'static Reliance,
    verdict: Builtins,
    asked: bool,
}

impl Unpatched {
    pub const fn new(reliance: &'static Reliance) -> Self {
        Self {
            reliance,
            verdict: Builtins::Unknown,
            asked: false,
        }
    }

    pub fn learn(&mut self, program: &Program<'_>, cx: &Cx<'_, '_>) {
        if !self.asked || self.verdict != Builtins::Unknown {
            return;
        }
        let module = has_module_syntax(program);
        if !intact(program, cx.scoping(), module, self.reliance) {
            self.verdict = Builtins::Written;
            return;
        }
        self.verdict = Builtins::Intact;
        cx.walk_whole_round();
    }

    pub fn holds(&mut self, cx: &mut Cx<'_, '_>) -> bool {
        if cx.opts.unsafe_transforms {
            return true;
        }
        if self.verdict == Builtins::Unknown && !self.asked {
            self.asked = true;
            cx.request_round();
        }
        self.verdict == Builtins::Intact
    }

    pub fn decided(&self) -> bool {
        self.verdict != Builtins::Unknown
    }
}
