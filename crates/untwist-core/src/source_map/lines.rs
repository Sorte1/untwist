const STRIDE: usize = 1 << 12;

pub(super) fn line_break(bytes: &[u8], at: usize) -> usize {
    match bytes.get(at) {
        Some(b'\n') => 1,
        Some(b'\r') => 1 + usize::from(bytes.get(at + 1) == Some(&b'\n')),
        Some(0xE2) if matches!(bytes.get(at + 1..at + 3), Some([0x80, 0xA8 | 0xA9])) => 3,
        _ => 0,
    }
}

pub(super) fn char_len(byte: u8) -> usize {
    match byte {
        0xC0..=0xDF => 2,
        0xE0..=0xEF => 3,
        0xF0..=0xFF => 4,
        _ => 1,
    }
}

pub(super) fn utf16_len(byte: u8) -> u32 {
    match byte {
        0x80..=0xBF => 0,
        0xF0..=0xFF => 2,
        _ => 1,
    }
}

fn utf16_units(bytes: &[u8]) -> u32 {
    bytes.iter().map(|byte| utf16_len(*byte)).sum()
}

pub(super) fn line_starts(bytes: &[u8]) -> Vec<usize> {
    let mut starts = vec![0];
    let mut at = 0;
    while at < bytes.len() {
        match line_break(bytes, at) {
            0 => at += 1,
            broke => {
                at += broke;
                starts.push(at);
            }
        }
    }
    starts
}

pub struct Positions<'t> {
    text: &'t [u8],
    lines: Vec<usize>,
    units: Vec<u32>,
}

impl<'t> Positions<'t> {
    pub fn new(text: &'t str) -> Self {
        let text = text.as_bytes();
        let mut units = Vec::with_capacity(text.len() / STRIDE + 2);
        let mut total = 0u32;
        for chunk in text.chunks(STRIDE) {
            units.push(total);
            total = total.saturating_add(utf16_units(chunk));
        }
        units.push(total);
        Self {
            text,
            lines: line_starts(text),
            units,
        }
    }

    fn units_before(&self, offset: usize) -> u32 {
        let block = offset / STRIDE;
        let counted = self.units.get(block).copied().unwrap_or_default();
        let rest = self.text.get(block * STRIDE..offset).unwrap_or_default();
        counted.saturating_add(utf16_units(rest))
    }

    pub fn of(&self, offset: usize) -> (u32, u32) {
        let offset = offset.min(self.text.len());
        let line = self
            .lines
            .partition_point(|start| *start <= offset)
            .saturating_sub(1);
        let start = self.lines.get(line).copied().unwrap_or_default();
        (
            u32::try_from(line).unwrap_or(u32::MAX),
            self.units_before(offset) - self.units_before(start),
        )
    }

    pub fn offset(&self, line: u32, column: u32) -> Option<usize> {
        let index = usize::try_from(line).ok()?;
        let start = *self.lines.get(index)?;
        let target = self.units_before(start).saturating_add(column);
        Some(
            self.first_reaching(start, target)
                .min(self.line_end(index, start)),
        )
    }

    fn line_end(&self, index: usize, start: usize) -> usize {
        let Some(next) = self.lines.get(index + 1).copied() else {
            return self.text.len();
        };
        (next.saturating_sub(3).max(start)..next)
            .find(|at| line_break(self.text, *at) == next - at)
            .unwrap_or(next)
    }

    fn first_reaching(&self, from: usize, target: u32) -> usize {
        let block = self
            .units
            .partition_point(|units| *units < target)
            .saturating_sub(1);
        let mut at = from.max(block * STRIDE).min(self.text.len());
        let mut reached = self.units_before(at);
        while let Some(byte) = self.text.get(at).copied() {
            if reached >= target && utf16_len(byte) != 0 {
                break;
            }
            reached = reached.saturating_add(utf16_len(byte));
            at += 1;
        }
        at
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::{char_len, line_break, Positions, STRIDE};

    const PIECES: [&str; 9] = [
        "a",
        "\u{e9}",
        "\u{20ac}",
        "\u{1f600}",
        "b",
        "\u{1f680}",
        "\u{7ff}",
        "c",
        "\u{ffff}",
    ];
    const BREAKS: [&str; 4] = ["\n", "\r\n", "\r", "\u{2028}"];
    const LINE_CHARS: [usize; 6] = [2_500, 9_000, 0, 1, 4_100, 700];

    fn walked_columns(text: &str, start: usize) -> Vec<usize> {
        let bytes = text.as_bytes();
        let mut at = start;
        let mut columns = vec![start];
        while at < bytes.len() && line_break(bytes, at) == 0 {
            let width = char_len(bytes[at]);
            at += width;
            columns.extend(std::iter::repeat_n(at, if width == 4 { 2 } else { 1 }));
        }
        columns.extend([at, at, at]);
        columns
    }

    fn mixed_line(chars: usize, seed: usize) -> String {
        (0..chars)
            .map(|at| PIECES[(at * 7 + seed) % PIECES.len()])
            .collect()
    }

    fn mixed_text(shift: usize) -> String {
        let mut text = "x".repeat(shift);
        for (index, chars) in LINE_CHARS.iter().enumerate() {
            text.push_str(&mixed_line(*chars, index + shift));
            text.push_str(BREAKS[index % BREAKS.len()]);
        }
        text.push_str(&mixed_line(1_300, shift));
        text
    }

    fn line_starts(text: &str) -> Vec<usize> {
        super::line_starts(text.as_bytes())
    }

    #[test]
    fn an_offset_round_trips_through_its_line_and_utf16_column() {
        let text = "ab\n\u{e9}\u{1f600}cd\nx";
        let positions = Positions::new(text);
        for offset in [0, 1, 3, 5, 9, 10, 12] {
            let (line, column) = positions.of(offset);
            assert_eq!(positions.offset(line, column), Some(offset), "{offset}");
        }
        assert_eq!(positions.offset(9, 0), None);
        assert_eq!(positions.offset(0, 40), Some(2));
    }

    #[test]
    fn offsets_match_a_plain_walk_across_unit_blocks_and_multi_byte_chars() {
        for shift in 0..4 {
            let text = mixed_text(shift);
            assert!(text.len() > 4 * STRIDE);
            let positions = Positions::new(&text);
            for (line, start) in line_starts(&text).into_iter().enumerate() {
                let line = u32::try_from(line).unwrap();
                for (column, expected) in walked_columns(&text, start).into_iter().enumerate() {
                    let column = u32::try_from(column).unwrap();
                    assert_eq!(
                        positions.offset(line, column),
                        Some(expected),
                        "shift {shift} line {line} column {column}"
                    );
                }
            }
        }
    }

    #[test]
    fn offsets_on_a_ten_megabyte_line_take_a_bounded_walk() {
        let text = "a\u{e9}\u{20ac}\u{1f600}".repeat(1_000_000);
        let positions = Positions::new(&text);
        let started = Instant::now();
        for step in 0..4_000usize {
            let offset = text.len() - 1 - step * 2_477 % text.len();
            let offset = (0..=offset)
                .rev()
                .find(|at| text.is_char_boundary(*at))
                .unwrap();
            let (line, column) = positions.of(offset);
            assert_eq!(positions.offset(line, column), Some(offset));
        }
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "{:?}",
            started.elapsed()
        );
    }
}
