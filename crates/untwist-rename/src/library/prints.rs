pub const PRINT_MAGIC: &[u8; 8] = b"UTPRINT1";
pub const PRINT_BITS: u32 = 16;
const MAX_BITS: u8 = 48;
const SLOT_BITS: u32 = 16;
pub const MAX_SLOTS: usize = 1 << SLOT_BITS;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrintSet {
    bits: u8,
    prints: Vec<u64>,
}

fn ceil_log2(count: usize) -> u32 {
    usize::BITS - count.saturating_sub(1).leading_zeros()
}

fn prefix(hash: u64, bits: u8) -> u64 {
    match bits {
        0 => 0,
        _ => hash >> (64 - u32::from(bits)),
    }
}

impl PrintSet {
    pub fn with_hashes(hashes: impl Iterator<Item = u64>) -> Self {
        let mut unique: Vec<u64> = hashes.collect();
        unique.sort_unstable();
        unique.dedup();
        let bits = (ceil_log2(unique.len()) + PRINT_BITS).min(u32::from(MAX_BITS)) as u8;
        let mut prints: Vec<u64> = unique.iter().map(|&hash| prefix(hash, bits)).collect();
        prints.dedup();
        Self { bits, prints }
    }

    pub fn holds(&self, hash: u64) -> bool {
        self.prints.binary_search(&prefix(hash, self.bits)).is_ok()
    }

    fn rice(&self) -> u8 {
        (u32::from(self.bits).saturating_sub(ceil_log2(self.prints.len().max(1)))) as u8
    }
}

struct BitWriter {
    bytes: Vec<u8>,
    used: u32,
}

impl BitWriter {
    fn bit(&mut self, on: bool) {
        if self.used.is_multiple_of(8) {
            self.bytes.push(0);
        }
        if on {
            let last = self.bytes.len() - 1;
            self.bytes[last] |= 1 << (self.used % 8);
        }
        self.used += 1;
    }

    fn value(&mut self, value: u64, bits: u8) {
        (0..bits).for_each(|bit| self.bit(value >> bit & 1 == 1));
    }
}

const WORD_BITS: usize = 57;

struct BitReader<'b> {
    bytes: &'b [u8],
    at: usize,
}

impl BitReader<'_> {
    fn total(&self) -> usize {
        self.bytes.len() * 8
    }

    fn word(&self) -> u64 {
        let start = self.at / 8;
        let word = match self.bytes.get(start..start + 8) {
            Some(eight) => u64::from_le_bytes(eight.try_into().unwrap_or_default()),
            None => {
                let mut buffer = [0u8; 8];
                let tail = self.bytes.get(start..).unwrap_or_default();
                buffer[..tail.len()].copy_from_slice(tail);
                u64::from_le_bytes(buffer)
            }
        };
        word >> (self.at % 8)
    }

    fn value(&mut self, bits: u8) -> Option<u64> {
        let bits = usize::from(bits);
        if self.at + bits > self.total() {
            return None;
        }
        let value = match bits {
            0 => 0,
            _ => self.word() & (u64::MAX >> (64 - bits)),
        };
        self.at += bits;
        Some(value)
    }

    fn unary(&mut self) -> Option<u64> {
        let mut count = 0u64;
        loop {
            let valid = self.total().checked_sub(self.at)?.min(WORD_BITS);
            if valid == 0 {
                return None;
            }
            let ones = (!self.word()).trailing_zeros() as usize;
            if ones < valid {
                self.at += ones + 1;
                return Some(count + ones as u64);
            }
            count += valid as u64;
            self.at += valid;
        }
    }
}

fn encode(set: &PrintSet) -> Vec<u8> {
    let rice = set.rice();
    let mut writer = BitWriter {
        bytes: Vec::new(),
        used: 0,
    };
    let mut previous = 0u64;
    for &print in &set.prints {
        let delta = print - previous;
        previous = print;
        (0..delta >> rice).for_each(|_| writer.bit(true));
        writer.bit(false);
        writer.value(delta, rice);
    }
    writer.bytes
}

fn decode(bytes: &[u8], bits: u8, rice: u8, count: usize) -> Option<Vec<u64>> {
    if bits > MAX_BITS || rice > bits || count > bytes.len() * 8 {
        return None;
    }
    let limit = (1u64 << bits) - 1;
    let mut reader = BitReader { bytes, at: 0 };
    let mut prints = Vec::with_capacity(count);
    let mut previous = 0u64;
    for index in 0..count {
        let delta = reader.unary()?.checked_mul(1 << rice)? | reader.value(rice)?;
        if index > 0 && delta == 0 {
            return None;
        }
        previous = previous
            .checked_add(delta)
            .filter(|&print| print <= limit)?;
        prints.push(previous);
    }
    (reader.at.div_ceil(8) == bytes.len()).then_some(prints)
}

pub fn print_file(entries: &[(String, PrintSet)]) -> Vec<u8> {
    let mut out = PRINT_MAGIC.to_vec();
    out.extend_from_slice(&(entries.len() as u32).to_le_bytes());
    for (id, set) in entries {
        let body = encode(set);
        out.extend_from_slice(&(id.len() as u32).to_le_bytes());
        out.extend_from_slice(id.as_bytes());
        out.push(set.bits);
        out.push(set.rice());
        out.extend_from_slice(&(set.prints.len() as u32).to_le_bytes());
        out.extend_from_slice(&(body.len() as u32).to_le_bytes());
        out.extend_from_slice(&body);
    }
    out
}

struct Reader<'b> {
    bytes: &'b [u8],
}

impl<'b> Reader<'b> {
    fn take(&mut self, count: usize) -> Option<&'b [u8]> {
        if self.bytes.len() < count {
            return None;
        }
        let (head, rest) = self.bytes.split_at(count);
        self.bytes = rest;
        Some(head)
    }

    fn byte(&mut self) -> Option<u8> {
        self.take(1)?.first().copied()
    }

    fn u32(&mut self) -> Option<usize> {
        usize::try_from(u32::from_le_bytes(self.take(4)?.try_into().ok()?)).ok()
    }
}

pub fn parse_print_file(bytes: &[u8]) -> Option<Vec<(String, PrintSet)>> {
    let mut reader = Reader { bytes };
    if reader.take(PRINT_MAGIC.len())? != PRINT_MAGIC {
        return None;
    }
    let entries = reader.u32()?;
    let mut out = Vec::new();
    for _ in 0..entries {
        let length = reader.u32()?;
        let id = std::str::from_utf8(reader.take(length)?).ok()?.to_string();
        let bits = reader.byte()?;
        let rice = reader.byte()?;
        let count = reader.u32()?;
        let body = reader.u32()?;
        let prints = decode(reader.take(body)?, bits, rice, count)?;
        out.push((id, PrintSet { bits, prints }));
    }
    reader.bytes.is_empty().then_some(out)
}

const BUCKET_BITS: u32 = 16;

fn sorted_entries(entries: Vec<u64>, bits: u8) -> Vec<u64> {
    let shift = (u32::from(bits) + SLOT_BITS).saturating_sub(BUCKET_BITS);
    let bucket = |entry: u64| (entry >> shift) as usize & ((1 << BUCKET_BITS) - 1);
    let mut starts = vec![0usize; (1 << BUCKET_BITS) + 1];
    for &entry in &entries {
        starts[bucket(entry) + 1] += 1;
    }
    for index in 1..starts.len() {
        starts[index] += starts[index - 1];
    }
    let mut next = starts.clone();
    let mut sorted = vec![0u64; entries.len()];
    for &entry in &entries {
        let slot = &mut next[bucket(entry)];
        sorted[*slot] = entry;
        *slot += 1;
    }
    for window in starts.windows(2) {
        sorted[window[0]..window[1]].sort_unstable();
    }
    sorted
}

#[derive(Clone, Debug, Default)]
pub struct PrintIndex {
    classes: Vec<(u8, Vec<u64>)>,
}

impl PrintIndex {
    pub fn new(sets: Vec<(usize, PrintSet)>) -> Option<Self> {
        let mut classes: std::collections::BTreeMap<u8, Vec<u64>> = Default::default();
        for (slot, set) in sets {
            if slot >= MAX_SLOTS {
                return None;
            }
            let class = classes.entry(set.bits).or_default();
            class.extend(
                set.prints
                    .iter()
                    .map(|&print| print << SLOT_BITS | slot as u64),
            );
        }
        let classes = classes
            .into_iter()
            .map(|(bits, entries)| (bits, sorted_entries(entries, bits)))
            .collect();
        Some(Self { classes })
    }

    pub fn slots(&self, hash: u64, mut found: impl FnMut(usize)) {
        for (bits, entries) in &self.classes {
            let print = prefix(hash, *bits);
            let start = entries.partition_point(|&entry| entry >> SLOT_BITS < print);
            entries[start..]
                .iter()
                .take_while(|&&entry| entry >> SLOT_BITS == print)
                .for_each(|&entry| found((entry & (MAX_SLOTS as u64 - 1)) as usize));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::hash::mix;

    fn hashes(count: u64, seed: u64) -> Vec<u64> {
        (0..count).map(|index| mix(index ^ seed << 40)).collect()
    }

    #[test]
    fn a_set_holds_every_hash_it_was_built_from() {
        let all = hashes(5_000, 1);
        let set = PrintSet::with_hashes(all.iter().copied());
        assert!(all.iter().all(|&hash| set.holds(hash)));
        assert_eq!(set.bits as u32, 13 + PRINT_BITS);
    }

    #[test]
    fn a_set_rarely_holds_a_foreign_hash() {
        let set = PrintSet::with_hashes(hashes(5_000, 1).into_iter());
        let foreign = hashes(200_000, 2);
        let false_hits = foreign.iter().filter(|&&hash| set.holds(hash)).count();
        assert!(false_hits < 40, "{false_hits}");
    }

    #[test]
    fn a_print_file_round_trips() {
        let entries = vec![
            (
                "three#1".to_string(),
                PrintSet::with_hashes(hashes(3_000, 3).into_iter()),
            ),
            (
                "@scope/b".to_string(),
                PrintSet::with_hashes(std::iter::empty()),
            ),
            (
                "ms".to_string(),
                PrintSet::with_hashes([0, u64::MAX].into_iter()),
            ),
        ];
        let bytes = print_file(&entries);
        assert_eq!(parse_print_file(&bytes), Some(entries));
        assert_eq!(parse_print_file(&bytes[..bytes.len() - 1]), None);
        let mut longer = bytes.clone();
        longer.push(0);
        assert_eq!(parse_print_file(&longer), None);
    }

    #[test]
    fn a_print_file_costs_about_eighteen_bits_a_key() {
        let set = PrintSet::with_hashes(hashes(100_000, 4).into_iter());
        let bytes = print_file(&[("big".to_string(), set)]);
        let bits = bytes.len() as f64 * 8.0 / 100_000.0;
        assert!((17.0..19.5).contains(&bits), "{bits}");
    }

    #[test]
    fn broken_bodies_are_refused() {
        let set = PrintSet::with_hashes(hashes(64, 5).into_iter());
        let bytes = print_file(&[("x".to_string(), set)]);
        for at in PRINT_MAGIC.len()..bytes.len() {
            let mut broken = bytes.clone();
            broken[at] ^= 0xff;
            if let Some(entries) = parse_print_file(&broken) {
                assert!(entries[0].1.prints.windows(2).all(|pair| pair[0] < pair[1]));
            }
        }
        assert_eq!(decode(&[0xff; 4], 8, 2, 1), None);
        assert_eq!(decode(&[], 60, 2, 0), None);
    }

    fn bit_by_bit(bytes: &[u8], bits: u8, rice: u8, count: usize) -> Option<Vec<u64>> {
        if bits > MAX_BITS || rice > bits || count > bytes.len() * 8 {
            return None;
        }
        let bit = |at: usize| Some(bytes.get(at / 8)? >> (at % 8) & 1 == 1);
        let mut at = 0;
        let mut prints = Vec::new();
        let mut previous = 0u64;
        for index in 0..count {
            let mut ones = 0u64;
            while bit(at)? {
                ones += 1;
                at += 1;
            }
            at += 1;
            let mut value = 0u64;
            for shift in 0..rice {
                value |= u64::from(bit(at)?) << shift;
                at += 1;
            }
            let delta = ones.checked_mul(1 << rice)? | value;
            if index > 0 && delta == 0 {
                return None;
            }
            previous = previous
                .checked_add(delta)
                .filter(|&print| print <= (1u64 << bits) - 1)?;
            prints.push(previous);
        }
        (at.div_ceil(8) == bytes.len()).then_some(prints)
    }

    #[test]
    fn decoding_reads_every_body_like_a_bit_by_bit_reader() {
        for (seed, count) in [(8u64, 1u64), (9, 7), (10, 300), (11, 20_000)] {
            let set = PrintSet::with_hashes(hashes(count, seed).into_iter());
            let body = encode(&set);
            let rice = set.rice();
            let found = decode(&body, set.bits, rice, set.prints.len());
            assert_eq!(found.as_ref(), Some(&set.prints));
            for at in (0..body.len()).step_by(body.len() / 50 + 1) {
                let mut broken = body.clone();
                broken[at] ^= 0x5a;
                for (bits, rice) in [(set.bits, rice), (set.bits, 0), (48, 48), (20, 3)] {
                    for count in [set.prints.len(), set.prints.len() / 2] {
                        assert_eq!(
                            decode(&broken, bits, rice, count),
                            bit_by_bit(&broken, bits, rice, count)
                        );
                    }
                }
            }
        }
        for body in [vec![0xff; 16], vec![0u8; 16], vec![0x80; 9], vec![]] {
            for rice in [0, 1, 7, 9, 40] {
                assert_eq!(decode(&body, 48, rice, 3), bit_by_bit(&body, 48, rice, 3));
            }
        }
    }

    #[test]
    fn bucketed_entries_sort_like_a_full_sort() {
        for bits in [16u8, 17, 29, 48] {
            let entries: Vec<u64> = hashes(50_000, u64::from(bits))
                .into_iter()
                .map(|hash| prefix(hash, bits) << SLOT_BITS | hash & 0xff)
                .chain([0, 0, 5])
                .collect();
            let mut expected = entries.clone();
            expected.sort_unstable();
            assert_eq!(sorted_entries(entries, bits), expected);
        }
    }

    #[test]
    fn an_index_finds_the_slots_that_hold_a_hash() {
        let first = hashes(1_000, 6);
        let second = hashes(10, 7);
        let index = PrintIndex::new(vec![
            (0, PrintSet::with_hashes(first.iter().copied())),
            (3, PrintSet::with_hashes(second.iter().copied())),
        ])
        .expect("an index");
        let found = |hash: u64| {
            let mut slots = Vec::new();
            index.slots(hash, |slot| slots.push(slot));
            slots
        };
        assert!(first.iter().all(|&hash| found(hash).contains(&0)));
        assert!(second.iter().all(|&hash| found(hash) == [3]));
        assert!(
            PrintIndex::new(vec![(MAX_SLOTS, PrintSet::with_hashes(std::iter::empty()))]).is_none()
        );
    }
}
