use untwist_deobfuscate::regexp_reads::StaticsReads;
use untwist_deobfuscate::watched_units::{Forbidden, Watched};

use super::input::InputResult;
use super::{Batch, Pipeline};

impl Pipeline {
    pub(super) fn keep_regexps_read_elsewhere(
        &self,
        batch: &Batch<'_>,
        results: Vec<InputResult>,
    ) -> Vec<InputResult> {
        let decoded = results.iter().any(|result| result.decoded_a_regexp_unit);
        if results.len() < 2 || !decoded {
            return results;
        }
        let read = results
            .iter()
            .map(|result| StaticsReads::of(&result.code))
            .fold(StaticsReads::default(), StaticsReads::joined);
        if !read.possible() {
            return results;
        }
        let _kept = Forbidden::enter(Watched::Regexp);
        results
            .into_iter()
            .zip(batch.sources)
            .enumerate()
            .map(
                |(index, (result, source))| match result.decoded_a_regexp_unit {
                    true => self.run_input(index, source, batch.reservation(index)),
                    false => result,
                },
            )
            .collect()
    }
}
