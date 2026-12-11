use oxc_ast::ast::Function;
use oxc_span::{GetSpan, Span};
use rustc_hash::FxHashMap;
use siphasher::sip128::{Hasher128, SipHasher13};
use std::hash::Hasher;

use crate::decode::{DecoderProgram, KeptUnits};
use crate::source::{compact_expression, compact_function};
use crate::value::Value;

pub type RotationKey = [u8; 16];

const UNIT_CHUNK: usize = 512;

pub(crate) trait Feed {
    fn write(&mut self, bytes: &[u8]);
}

impl Feed for SipHasher13 {
    fn write(&mut self, bytes: &[u8]) {
        Hasher::write(self, bytes);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct MemoCounters {
    pub(crate) stored: usize,
    pub(crate) searches: usize,
    pub(crate) hits: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Searched {
    pub(crate) rotation: usize,
    pub(crate) steps: u64,
    pub(crate) peak_call_depth: u32,
}

#[derive(Default)]
pub struct RotationMemo {
    entries: FxHashMap<RotationKey, Searched>,
    searches: usize,
    hits: usize,
    pub(crate) units: KeptUnits,
}

impl RotationMemo {
    pub fn searches(&self) -> usize {
        self.searches
    }

    pub fn hits(&self) -> usize {
        self.hits
    }

    pub fn unit_hits(&self) -> usize {
        self.units.hits()
    }

    pub fn failed_unit_hits(&self) -> usize {
        self.units.failure_hits()
    }

    pub fn stored(&self) -> usize {
        self.entries.len()
    }

    pub(crate) fn cached(&self, key: &RotationKey) -> Option<Searched> {
        self.entries.get(key).copied()
    }

    pub(crate) fn record_hit(&mut self) {
        self.hits += 1;
    }

    pub(crate) fn record_search(&mut self) {
        self.searches += 1;
    }

    pub(crate) fn counters(&self) -> MemoCounters {
        MemoCounters {
            stored: self.entries.len(),
            searches: self.searches,
            hits: self.hits,
        }
    }

    pub(crate) fn restore_counted(&mut self, counters: MemoCounters) {
        self.searches = counters.searches;
        self.hits = counters.hits;
    }

    pub fn hold_units(&mut self, holding: bool) {
        self.units.hold(holding);
    }

    pub fn keep_held_units(&mut self) {
        self.units.keep_held();
    }

    pub fn drop_held_units(&mut self) {
        self.units.drop_held();
    }

    pub(crate) fn add_counted(&mut self, searches: usize, hits: usize) {
        self.searches += searches;
        self.hits += hits;
    }

    pub(crate) fn store(&mut self, key: RotationKey, searched: Searched) {
        self.entries.entry(key).or_insert(searched);
    }
}

fn hash_units<H: Feed>(hasher: &mut H, units: &[u16]) {
    let mut buffer = [0u8; UNIT_CHUNK];
    let mut filled = 0usize;
    for unit in units {
        for byte in unit.to_le_bytes() {
            if let Some(slot) = buffer.get_mut(filled) {
                *slot = byte;
                filled += 1;
            }
        }
        if filled == buffer.len() {
            hasher.write(&buffer);
            filled = 0;
        }
    }
    if let Some(tail) = buffer.get(..filled) {
        hasher.write(tail);
    }
}

pub(crate) fn hash_text<H: Feed>(hasher: &mut H, text: &str) {
    hasher.write(&(text.len() as u64).to_le_bytes());
    hasher.write(text.as_bytes());
}

pub(crate) fn hash_span<H: Feed>(hasher: &mut H, span: Span) {
    hasher.write(&span.start.to_le_bytes());
    hasher.write(&span.end.to_le_bytes());
}

fn hash_element<H: Feed>(hasher: &mut H, value: &Value<'_>) -> bool {
    match value {
        Value::Undefined => hasher.write(&[0u8]),
        Value::Null => hasher.write(&[1u8]),
        Value::Bool(flag) => hasher.write(&[2u8, u8::from(*flag)]),
        Value::Number(number) => {
            hasher.write(&[3u8]);
            hasher.write(&number.to_bits().to_le_bytes());
        }
        Value::Str(text) => {
            hasher.write(&[4u8]);
            hasher.write(&(text.len() as u64).to_le_bytes());
            hash_units(hasher, text.units());
        }
        Value::Object(_) => return false,
    }
    true
}

fn hash_source_span<H: Feed>(hasher: &mut H, source_text: &str, span: Span) {
    let Some(text) = source_text.get(span.start as usize..span.end as usize) else {
        hasher.write(&[0u8]);
        return;
    };
    hasher.write(&[1u8]);
    hash_text(hasher, text);
}

pub(crate) fn hash_function<H: Feed>(
    hasher: &mut H,
    source_text: &str,
    name: &str,
    function: &Function<'_>,
) {
    hash_text(hasher, name);
    hash_span(hasher, function.span());
    hash_source_span(hasher, source_text, function.span());
    hash_text(hasher, &compact_function(function));
}

pub(crate) fn hash_decoders<H: Feed>(hasher: &mut H, program: &DecoderProgram<'_>) {
    hasher.write(&(program.decoders.len() as u64).to_le_bytes());
    for decoder in &program.decoders {
        hash_function(hasher, program.source_text, decoder.name, decoder.function);
    }
}

pub(crate) fn hash_rotator<H: Feed>(hasher: &mut H, program: &DecoderProgram<'_>) {
    let Some(rotator) = program.rotator else {
        hasher.write(&[0u8]);
        return;
    };
    hasher.write(&[1u8]);
    hash_span(hasher, rotator.span());
    hash_source_span(hasher, program.source_text, rotator.span());
    hash_text(hasher, &compact_expression(rotator));
}

pub(crate) fn machinery_key(
    program: &DecoderProgram<'_>,
    elements: &[Value<'_>],
) -> Option<RotationKey> {
    let mut hasher = SipHasher13::new();
    Feed::write(
        &mut hasher,
        &(program.source_text.len() as u64).to_le_bytes(),
    );
    hash_function(
        &mut hasher,
        program.source_text,
        program.string_array.name,
        program.string_array.function,
    );
    Feed::write(&mut hasher, &(elements.len() as u64).to_le_bytes());
    for element in elements {
        if !hash_element(&mut hasher, element) {
            return None;
        }
    }
    hash_decoders(&mut hasher, program);
    hash_rotator(&mut hasher, program);
    Some(hasher.finish128().as_bytes())
}

#[cfg(test)]
mod tests {
    use super::{hash_element, RotationKey, RotationMemo, Searched};
    use crate::value::Value;
    use siphasher::sip128::{Hasher128, SipHasher13};
    use std::time::{Duration, Instant};

    fn elements_key(texts: &[&str]) -> [u8; 16] {
        let mut hasher = SipHasher13::new();
        for text in texts {
            assert!(hash_element(&mut hasher, &Value::string(text)));
        }
        hasher.finish128().as_bytes()
    }

    #[test]
    fn element_keys_follow_the_element_boundaries_and_long_strings() {
        let long = "x".repeat(700);
        let longer = format!("{long}y");
        assert_eq!(elements_key(&["ab", "c"]), elements_key(&["ab", "c"]));
        assert_ne!(elements_key(&["ab", "c"]), elements_key(&["a", "bc"]));
        assert_ne!(elements_key(&[&long]), elements_key(&[&longer]));
        assert_eq!(elements_key(&[&longer]), elements_key(&[&longer]));
    }

    fn searched(rotation: usize) -> Searched {
        Searched {
            rotation,
            steps: 0,
            peak_call_depth: 0,
        }
    }

    fn key(index: usize) -> RotationKey {
        let mut key = [0u8; 16];
        key[..8].copy_from_slice(&index.to_le_bytes());
        key
    }

    fn fill_and_read(count: usize) -> Duration {
        (0..3)
            .map(|_| {
                let started = Instant::now();
                let mut memo = RotationMemo::default();
                for index in 0..count {
                    memo.store(key(index), searched(index));
                }
                for index in 0..count {
                    assert_eq!(memo.cached(&key(index)), Some(searched(index)));
                }
                started.elapsed()
            })
            .min()
            .unwrap_or_default()
    }

    #[test]
    fn many_kept_rotations_are_found_without_a_scan() {
        let small = fill_and_read(2_000).max(Duration::from_micros(200));
        let large = fill_and_read(8_000);
        let ratio = large.as_secs_f64() / small.as_secs_f64();
        assert!(
            ratio < 8.0,
            "8000 rotations took {large:?}, 2000 took {small:?}"
        );
    }

    #[test]
    fn the_first_stored_rotation_for_a_key_wins() {
        let mut memo = RotationMemo::default();
        memo.store(key(1), searched(3));
        memo.store(key(1), searched(5));
        assert_eq!(memo.cached(&key(1)), Some(searched(3)));
        assert_eq!(memo.stored(), 1);
    }
}
