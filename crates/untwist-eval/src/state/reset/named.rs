use oxc_ast::ast::Statement;
use oxc_span::Span;

use super::{candidate, named_keys_of};

pub(in crate::state) struct NamedReset<'a> {
    pub(in crate::state) region: Span,
    pub(in crate::state) writes: [Span; 2],
    pub(in crate::state) memo: &'a str,
    pub(in crate::state) tested: &'a str,
    pub(in crate::state) stored: &'a str,
}

pub(in crate::state) fn find_named<'a>(
    statements: &[Statement<'a>],
    decoder: &'a str,
    string_array: &str,
) -> Option<NamedReset<'a>> {
    statements
        .iter()
        .enumerate()
        .filter_map(|(index, statement)| candidate(index, statement))
        .find_map(|found| {
            let (keys, stored) = named_keys_of(statements, &found, decoder, string_array)?;
            Some(NamedReset {
                region: found.region,
                writes: [found.reset.span, found.store.span],
                memo: keys.memo,
                tested: keys.state,
                stored,
            })
        })
}
