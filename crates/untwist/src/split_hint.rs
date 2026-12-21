use oxc_allocator::Allocator;

use crate::pipeline::admits_reparse;
use crate::{Options, Output};

#[derive(Clone, Copy, Debug)]
pub struct SplitHint {
    asked: bool,
    unpack: untwist_unpack::UnpackOptions,
}

impl SplitHint {
    pub fn of(options: &Options) -> Self {
        SplitHint {
            asked: options.unpack && !options.split_assume_modules,
            unpack: untwist_unpack::UnpackOptions {
                split_hoisted: true,
                assume_modules: true,
                conservative: !options.extended(),
                trust_free_loader: options.unsafe_transforms,
                prove_frames: !options.unsafe_transforms,
                trust_builtins: options.unsafe_transforms,
                trust_names: options.unsafe_transforms,
                module_goal: options.module_goal,
            },
        }
    }

    pub fn splits_when_assumed(self, output: &Output) -> bool {
        self.text_of(output).is_some_and(|code| self.splits(code))
    }

    pub fn text_of(self, output: &Output) -> Option<&str> {
        if !self.asked || output.bundle.is_some() {
            return None;
        }
        match output.codes.as_slice() {
            [code] => Some(code),
            _ => None,
        }
    }

    pub fn splits(self, code: &str) -> bool {
        if !admits_reparse(code) {
            return false;
        }
        let alloc = Allocator::default();
        let parsed = untwist_core::parse::parse_program(&alloc, code);
        untwist_unpack::splits_with(&alloc, &parsed.program, self.unpack)
    }
}
