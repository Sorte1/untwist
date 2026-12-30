use std::borrow::Cow;
use std::cell::LazyCell;

use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_span::Span;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};
use untwist_core::ast_util::readonly::ObjectUses;
use untwist_core::semantic::builtins::{patch_is_seen, unpatched_in_every_input, Reliance};

use super::nested_proof::callee_spans;

const KEEPS_ITS_RECEIVER: [&str; 5] = [
    "hasOwnProperty",
    "isPrototypeOf",
    "propertyIsEnumerable",
    "toLocaleString",
    "toString",
];

const EVERY_OBJECT: Reliance = Reliance {
    roots: &["Object"],
    members: &[],
};

pub(super) type OwnKeys<'p> = FxHashMap<SymbolId, FxHashSet<Cow<'p, str>>>;

fn reads_past_the_literal(uses: &ObjectUses, own: &FxHashSet<Cow<'_, str>>) -> bool {
    uses.reads
        .iter()
        .any(|read| !own.contains(read.name.as_str()))
}

pub(super) fn count_handed_out_objects(
    program: &Program<'_>,
    scoping: &Scoping,
    own_keys: &OwnKeys<'_>,
    scanned: &mut FxHashMap<SymbolId, ObjectUses>,
) {
    let reaching: FxHashSet<SymbolId> = own_keys
        .iter()
        .filter(|(symbol, own)| {
            scanned
                .get(symbol)
                .is_some_and(|uses| reads_past_the_literal(uses, own))
        })
        .map(|(symbol, _)| *symbol)
        .collect();
    if reaching.is_empty() {
        return;
    }
    let called = callee_spans(program, scoping, &reaching);
    let is_unpatched = LazyCell::new(|| unpatched_in_every_input(program, scoping, &EVERY_OBJECT));
    let is_seen_patched = LazyCell::new(|| patch_is_seen(program, scoping, &EVERY_OBJECT));
    for symbol in &reaching {
        let (Some(own), Some(uses)) = (own_keys.get(symbol), scanned.get_mut(symbol)) else {
            continue;
        };
        let mut handed_out: Vec<Span> = Vec::new();
        uses.reads.retain(|read| {
            let name = read.name.as_str();
            let keeps = own.contains(name)
                || match called.contains(&read.member_span) {
                    true => KEEPS_ITS_RECEIVER.contains(&name) && *is_unpatched,
                    false => !*is_seen_patched,
                };
            if !keeps {
                handed_out.push(read.object_span);
            }
            keeps
        });
        uses.opaque = uses
            .opaque
            .saturating_add(u32::try_from(handed_out.len()).unwrap_or(u32::MAX));
        uses.opaque_spans.extend(handed_out);
    }
}
