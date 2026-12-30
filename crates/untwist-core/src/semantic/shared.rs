use std::cell::RefCell;
use std::rc::Rc;

use rustc_hash::{FxHashMap, FxHashSet};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SharedGlobals {
    pub every_name: bool,
    pub names: FxHashSet<String>,
    pub every_foreign: bool,
    pub foreign: FxHashSet<String>,
    pub other_scripts: bool,
    pub observed_elsewhere: bool,
    pub named_elsewhere: FxHashSet<String>,
    pub names_read_elsewhere: bool,
    pub every_lexical_elsewhere: bool,
    pub lexical_elsewhere: FxHashSet<String>,
    pub every_foreign_input: Option<usize>,
    pub foreign_inputs: FxHashMap<String, usize>,
    pub named_inputs: FxHashMap<String, usize>,
    pub keyed_elsewhere: FxHashSet<String>,
    pub unknown_globals_input: Option<usize>,
    pub window_escapes_elsewhere: bool,
    pub window_written_elsewhere: bool,
    pub builtins_reached_elsewhere: bool,
}

impl SharedGlobals {
    pub fn is_empty(&self) -> bool {
        !self.every_name
            && self.names.is_empty()
            && !self.every_foreign
            && self.foreign.is_empty()
            && !self.other_scripts
            && !self.observed_elsewhere
            && self.named_elsewhere.is_empty()
            && !self.names_read_elsewhere
            && !self.every_lexical_elsewhere
            && self.lexical_elsewhere.is_empty()
            && !self.window_escapes_elsewhere
            && !self.window_written_elsewhere
            && !self.builtins_reached_elsewhere
    }

    pub fn foreign_only(self) -> Self {
        Self {
            every_name: false,
            names: FxHashSet::default(),
            ..self
        }
    }

    pub fn is_foreign(&self, name: &str) -> bool {
        self.every_foreign || self.foreign.contains(name)
    }

    pub fn contains(&self, name: &str) -> bool {
        self.every_name || self.names.contains(name)
    }
}

thread_local! {
    static SHARED_GLOBALS: RefCell<Option<Rc<SharedGlobals>>> = const { RefCell::new(None) };
}

pub struct SharedGlobalsGuard {
    previous: Option<Rc<SharedGlobals>>,
}

impl Drop for SharedGlobalsGuard {
    fn drop(&mut self) {
        let previous = self.previous.take();
        SHARED_GLOBALS.with(|cell| *cell.borrow_mut() = previous);
    }
}

pub fn assume_shared_globals(shared: Option<SharedGlobals>) -> SharedGlobalsGuard {
    let next = shared.filter(|shared| !shared.is_empty()).map(Rc::new);
    let previous = SHARED_GLOBALS.with(|cell| cell.replace(next));
    SharedGlobalsGuard { previous }
}

pub fn is_shared_global(name: &str) -> bool {
    SHARED_GLOBALS.with(|cell| {
        cell.borrow()
            .as_ref()
            .is_some_and(|shared| shared.contains(name))
    })
}

pub fn is_foreign_global(name: &str) -> bool {
    SHARED_GLOBALS.with(|cell| {
        cell.borrow()
            .as_ref()
            .is_some_and(|shared| shared.is_foreign(name))
    })
}

pub fn first_input_writing<'n>(names: impl IntoIterator<Item = &'n str>) -> Option<usize> {
    SHARED_GLOBALS.with(|cell| {
        let shared = cell.borrow();
        let shared = shared.as_ref()?;
        names
            .into_iter()
            .filter_map(|name| shared.foreign_inputs.get(name).copied())
            .chain(shared.every_foreign_input)
            .min()
    })
}

pub fn first_input_naming<'n>(names: impl IntoIterator<Item = &'n str>) -> Option<usize> {
    SHARED_GLOBALS.with(|cell| {
        let shared = cell.borrow();
        let shared = shared.as_ref()?;
        names
            .into_iter()
            .filter_map(|name| shared.named_inputs.get(name).copied())
            .chain(shared.every_foreign_input)
            .chain(shared.unknown_globals_input)
            .min()
    })
}

pub fn keyed_by_another_input(name: &str) -> bool {
    SHARED_GLOBALS.with(|cell| {
        cell.borrow()
            .as_ref()
            .is_some_and(|shared| shared.keyed_elsewhere.contains(name))
    })
}

pub fn top_level_names_fixed(counter_shared: bool) -> bool {
    SHARED_GLOBALS.with(|cell| {
        cell.borrow().as_ref().is_some_and(|shared| {
            shared.observed_elsewhere || (shared.other_scripts && !counter_shared)
        })
    })
}

pub fn named_by_another_input(name: &str) -> bool {
    SHARED_GLOBALS.with(|cell| {
        cell.borrow()
            .as_ref()
            .is_some_and(|shared| shared.named_elsewhere.contains(name))
    })
}

pub fn declared_lexically_by_another_input(name: &str) -> bool {
    SHARED_GLOBALS.with(|cell| {
        cell.borrow().as_ref().is_some_and(|shared| {
            shared.every_lexical_elsewhere || shared.lexical_elsewhere.contains(name)
        })
    })
}

pub fn names_read_by_another_input() -> bool {
    SHARED_GLOBALS.with(|cell| {
        cell.borrow()
            .as_ref()
            .is_some_and(|shared| shared.names_read_elsewhere)
    })
}

pub fn every_global_foreign() -> bool {
    SHARED_GLOBALS.with(|cell| {
        cell.borrow()
            .as_ref()
            .is_some_and(|shared| shared.every_foreign)
    })
}

pub fn builtins_reached_elsewhere() -> bool {
    in_shared(|shared| shared.builtins_reached_elsewhere)
}

pub fn window_escapes_elsewhere() -> bool {
    in_shared(|shared| shared.window_escapes_elsewhere)
}

pub fn window_written_elsewhere() -> bool {
    in_shared(|shared| shared.window_written_elsewhere)
}

fn in_shared(holds: impl Fn(&SharedGlobals) -> bool) -> bool {
    SHARED_GLOBALS.with(|cell| cell.borrow().as_deref().is_some_and(holds))
}

pub fn other_inputs_given() -> bool {
    SHARED_GLOBALS.with(|cell| cell.borrow().is_some())
}
