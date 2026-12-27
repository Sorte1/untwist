use oxc_span::Span;

use super::super::collect::runs_straight;
use super::{candidate, named_keys_of, uses_are_exact, Decoder, Keys, ACCESSES_OF_ONE_ROLE};

pub(in crate::state) struct NamedReset<'a> {
    pub(in crate::state) test: Span,
    pub(in crate::state) region: Span,
    pub(in crate::state) memo_write: Span,
    pub(in crate::state) state_write: Span,
    pub(in crate::state) memo: &'a str,
    pub(in crate::state) tested: &'a str,
    pub(in crate::state) stored: &'a str,
}

fn exact_accesses(keys: &Keys<'_>, init_flag: &str) -> u32 {
    if keys.state == keys.stored && keys.state == init_flag {
        2 * ACCESSES_OF_ONE_ROLE
    } else {
        ACCESSES_OF_ONE_ROLE
    }
}

pub(in crate::state) fn find_named<'a>(
    decoder: &Decoder<'_, 'a>,
    init_flag: &str,
) -> Option<NamedReset<'a>> {
    let statements = &decoder.function.body.as_ref()?.statements;
    statements
        .iter()
        .enumerate()
        .filter_map(|(index, statement)| candidate(index, statement))
        .filter(|found| runs_straight(&statements[..found.index]))
        .find_map(|found| {
            let keys = named_keys_of(statements, &found, decoder.name, decoder.string_array)?;
            let keys = Keys {
                state_accesses: exact_accesses(&keys, init_flag),
                ..keys
            };
            uses_are_exact(decoder.function, &keys).then_some(NamedReset {
                test: oxc_span::GetSpan::span(found.test),
                region: found.region,
                memo_write: found.reset.span,
                state_write: found.store.span,
                memo: keys.memo,
                tested: keys.state,
                stored: keys.stored,
            })
        })
}
