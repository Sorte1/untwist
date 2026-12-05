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

struct BitReader<'b> {
    bytes: &'b [u8],
    at: usize,
}

impl BitReader<'_> {
    fn bit(&mut self) -> Option<bool> {
        let byte = self.bytes.get(self.at / 8)?;
        let on = byte >> (self.at % 8) & 1 == 1;
        self.at += 1;
        Some(on)
    }

    fn value(&mut self, bits: u8) -> Option<u64> {
        (0..bits).try_fold(0u64, |value, bit| {
            Some(value | u64::from(self.bit()?) << bit)
        })
    }

    fn unary(&mut self) -> Option<u64> {
        let mut count = 0u64;
        while self.bit()? {
            count += 1;
        }
        Some(count)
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
            .map(|(bits, mut entries)| {
                entries.sort_unstable();
                (bits, entries)
            })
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
