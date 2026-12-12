use std::cell::{OnceCell, RefCell};

use oxc_ast::ast::Program;
use oxc_semantic::Scoping;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};

use super::{expanded_shape, Emitter, ExactShape, PolyHash, Shaped, Sink, Unit, UnitNode};
use crate::library::audit;

#[derive(Default)]
pub(super) struct Expanded {
    loose: OnceCell<FxHashMap<usize, (u32, u64)>>,
    shapes: RefCell<FxHashMap<usize, ExactShape>>,
}

fn address(node: UnitNode<'_, '_>) -> usize {
    match node {
        UnitNode::Function(function) => std::ptr::from_ref(function) as usize,
        UnitNode::Arrow(arrow) => std::ptr::from_ref(arrow) as usize,
        UnitNode::Program(program) => std::ptr::from_ref(program) as usize,
    }
}

pub(super) fn walked_loose<'n, 'a>(
    program: &'n Program<'a>,
    scoping: &'n Scoping,
    single: FxHashSet<SymbolId>,
) -> FxHashMap<usize, (u32, u64)> {
    let mut emitter = Emitter::new(scoping, Sink::Prefix(PolyHash::new()), single);
    emitter.collect_units = true;
    emitter.expand = true;
    emitter.visit_program_body(program);
    let count = emitter.count;
    let Sink::Prefix(prefix) = &emitter.sink else {
        unreachable!("the program was walked into a prefix hash")
    };
    emitter
        .units
        .iter()
        .map(|unit| (address(unit.node), unit.loose_key(prefix)))
        .chain([(
            address(UnitNode::Program(program)),
            (count, prefix.range(0, count)),
        )])
        .collect()
}

impl<'n, 'a> Shaped<'n, 'a> {
    fn program(&self) -> Option<&'n Program<'a>> {
        self.units.iter().rev().find_map(|unit| match unit.node {
            UnitNode::Program(program) => Some(program),
            _ => None,
        })
    }

    fn walked(&self, unit: &Unit<'n, 'a>, scoping: &Scoping) -> Option<(u32, u64)> {
        let known = self.expanded.loose.get_or_init(|| match self.program() {
            Some(program) => walked_loose(program, scoping, self.single.clone()),
            None => FxHashMap::default(),
        });
        known.get(&address(unit.node)).copied()
    }

    pub fn expanded_loose_of(&self, index: usize, scoping: &Scoping) -> (u32, u64) {
        if let Some(shape) = self.expanded.shapes.borrow().get(&index) {
            return shape.loose;
        }
        let unit = &self.units[index];
        let Some(loose) = self.walked(unit, scoping) else {
            return self.expanded_shape_of(index, scoping).loose;
        };
        if audit::auditing_shapes() {
            audit::check_expanded_loose(loose, expanded_shape(unit, scoping).loose);
        }
        loose
    }

    pub fn expanded_shape_of(&self, index: usize, scoping: &Scoping) -> ExactShape {
        if let Some(shape) = self.expanded.shapes.borrow().get(&index) {
            return shape.clone();
        }
        let shape = expanded_shape(&self.units[index], scoping);
        self.expanded
            .shapes
            .borrow_mut()
            .insert(index, shape.clone());
        shape
    }
}

#[cfg(test)]
mod tests {
    use oxc_allocator::Allocator;
    use untwist_core::parse::parse_program;
    use untwist_core::semantic::build_scoping;

    use super::super::{expanded_shape, shape_program};
    use super::address;

    const SOURCES: [&str; 6] = [
        "var keys = {}; var hasKeys;
(function () { if (hasKeys) return keys; hasKeys = 1; keys.all = Object.keys; })();",
        "var a = {}; var hasA; var b; var hasB;
(function () { if (hasA) return a; hasA = 1; var own = function () { if (hasB) return b; hasB = 1; return b = Object.getOwnPropertyNames(Object.prototype).length; }(); a.count = own + Object.keys(Object).length; })();",
        "(function () { var m; var h; var n; var g;
const outer = () => { (function () { if (h) return m; h = 1; m.a = this; })(); return arguments; };
function inner() { let x = 1; for (let i = 0; i < 3; i++) { const y = i; x += y; } (function () { if (g) return n; g = 1; n.b = x; })(); return x; }
label: for (;;) { break label; }
return [outer, inner]; })();",
        "var e = {}; var f;
function user() { const q = (function () { if (f) return e; f = 1; e.c = 2; return e; })(); let r = q; return r; }
user();",
        "!function () { var s = {}; var t; var z = () => { (function () { if (t) return s; t = 1; s.k = this; })(); return () => this; }; z(); }();",
        "let w; const o = {}; let p;
switch (w) { case 1: let u = 2; (function () { if (p) return o; p = 1; o.u = u; })(); }",
    ];

    #[test]
    fn the_walked_expanded_loose_key_equals_each_units_own_expanded_shape() {
        let mut compared = 0;
        for source in SOURCES {
            let alloc = Allocator::default();
            let parsed = parse_program(&alloc, source);
            let sem = build_scoping(&parsed.program);
            let shaped = shape_program(&parsed.program, &sem.scoping);
            assert!(!shaped.inlined.is_empty(), "{source}");
            let walked = super::walked_loose(&parsed.program, &sem.scoping, shaped.single.clone());
            for unit in &shaped.units {
                let fresh = expanded_shape(unit, &sem.scoping).loose;
                assert_eq!(walked.get(&address(unit.node)), Some(&fresh), "{source}");
                compared += 1;
            }
        }
        assert!(compared > SOURCES.len());
    }

    #[test]
    fn the_expanded_loose_key_of_a_unit_equals_its_memoized_expanded_shape() {
        let alloc = Allocator::default();
        let parsed = parse_program(&alloc, SOURCES[2]);
        let sem = build_scoping(&parsed.program);
        let shaped = shape_program(&parsed.program, &sem.scoping);
        for index in 0..shaped.units.len() {
            let loose = shaped.expanded_loose_of(index, &sem.scoping);
            let shape = shaped.expanded_shape_of(index, &sem.scoping);
            assert_eq!(loose, shape.loose);
            assert_eq!(shaped.expanded_loose_of(index, &sem.scoping), loose);
        }
    }
}
