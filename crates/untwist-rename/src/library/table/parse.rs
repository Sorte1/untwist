use super::super::lists::number;
use super::{Role, Row};

#[derive(Clone)]
pub(super) struct TextLines<'t> {
    pub(super) rest: &'t str,
}

impl<'t> Iterator for TextLines<'t> {
    type Item = &'t str;

    fn next(&mut self) -> Option<&'t str> {
        if self.rest.is_empty() {
            return None;
        }
        let Some(at) = memchr::memchr(b'\n', self.rest.as_bytes()) else {
            return Some(std::mem::take(&mut self.rest));
        };
        let line = &self.rest[..at];
        self.rest = &self.rest[at + 1..];
        Some(line.strip_suffix('\r').unwrap_or(line))
    }
}

const ROW_FIELDS: usize = 10;
const LOOSE_DIGITS: usize = 8;
const EXACT_DIGITS: usize = 16;
const EXACT_START: usize = LOOSE_DIGITS + 1;
const NUMBERS_START: usize = EXACT_START + EXACT_DIGITS + 1;

fn row_fields(line: &str) -> Option<[&str; ROW_FIELDS]> {
    let mut fields = [""; ROW_FIELDS];
    let (mut index, mut start) = (0, 0);
    for (at, byte) in line.bytes().enumerate() {
        if byte == b'\t' {
            *fields.get_mut(index)? = line.get(start..at)?;
            index += 1;
            start = at + 1;
        }
    }
    *fields.get_mut(index)? = line.get(start..)?;
    (index + 1 == ROW_FIELDS).then_some(fields)
}

pub(super) fn parse_row(line: &str) -> Option<Row> {
    let [loose, exact, label, versions, module, role, own, inner, outer, specific] =
        row_fields(line)?;
    Some(Row {
        loose: u32::from_str_radix(loose, 16).ok()?,
        exact: u64::from_str_radix(exact, 16).ok()?,
        label: number(label)?,
        versions: number(versions)?,
        module: number(module)?,
        role: Role::from_code(role)?,
        own: number(own)?,
        inner: number(inner)?,
        outer: number(outer)?,
        specific: number(specific)?,
        collection: false,
    })
}

const NOT_HEX: u8 = 0x10;
const MAX_DIGITS: usize = 9;

const HEX: [u8; 256] = {
    let mut table = [NOT_HEX; 256];
    let mut byte = 0;
    while byte < 256 {
        table[byte] = match byte as u8 {
            digit @ b'0'..=b'9' => digit - b'0',
            letter @ b'a'..=b'f' => letter - b'a' + 10,
            letter @ b'A'..=b'F' => letter - b'A' + 10,
            _ => NOT_HEX,
        };
        byte += 1;
    }
    table
};

fn hex<const N: usize>(digits: &[u8; N]) -> Option<u64> {
    let mut value = 0u64;
    let mut seen = 0u8;
    for &byte in digits {
        let digit = HEX[usize::from(byte)];
        seen |= digit;
        value = value << 4 | u64::from(digit);
    }
    (seen & NOT_HEX == 0).then_some(value)
}

fn digits_at<const N: usize>(bytes: &[u8], start: usize) -> Option<&[u8; N]> {
    bytes.get(start..start + N)?.try_into().ok()
}

struct Cursor<'b> {
    bytes: &'b [u8],
    at: usize,
}

impl Cursor<'_> {
    fn decimal(&mut self) -> Option<u32> {
        let start = self.at;
        let mut value = 0u32;
        while let Some(&byte) = self.bytes.get(self.at) {
            let digit = byte.wrapping_sub(b'0');
            if digit >= 10 {
                break;
            }
            value = value.wrapping_mul(10).wrapping_add(u32::from(digit));
            self.at += 1;
        }
        let read = self.at - start;
        (read > 0 && read <= MAX_DIGITS).then_some(value)
    }

    fn tab(&mut self) -> Option<()> {
        let tab = self.bytes.get(self.at) == Some(&b'\t');
        self.at += 1;
        tab.then_some(())
    }

    fn field(&mut self) -> Option<u32> {
        let value = self.decimal()?;
        self.tab()?;
        Some(value)
    }

    fn role(&mut self) -> Option<Role> {
        let role = self.bytes.get(self.at..self.at + 1)?;
        self.at += 1;
        let role = Role::from_code(std::str::from_utf8(role).ok()?)?;
        self.tab()?;
        Some(role)
    }

    fn line_end(&mut self) -> Option<()> {
        match self.bytes.get(self.at) {
            None => Some(()),
            Some(b'\n') => {
                self.at += 1;
                Some(())
            }
            Some(_) => None,
        }
    }
}

fn canonical_row(bytes: &[u8]) -> Option<(Row, usize)> {
    let loose = u32::try_from(hex(digits_at::<LOOSE_DIGITS>(bytes, 0)?)?).ok()?;
    (bytes.get(LOOSE_DIGITS) == Some(&b'\t')).then_some(())?;
    let exact = hex(digits_at::<EXACT_DIGITS>(bytes, EXACT_START)?)?;
    (bytes.get(NUMBERS_START - 1) == Some(&b'\t')).then_some(())?;
    let mut cursor = Cursor {
        bytes,
        at: NUMBERS_START,
    };
    let row = Row {
        loose,
        exact,
        label: cursor.field()?,
        versions: cursor.field()?,
        module: cursor.field()?,
        role: cursor.role()?,
        own: cursor.field()?,
        inner: cursor.field()?,
        outer: cursor.field()?,
        specific: cursor.decimal()?,
        collection: false,
    };
    cursor.line_end()?;
    Some((row, cursor.at))
}

pub(super) fn next_row(lines: &mut TextLines<'_>) -> Option<Option<Row>> {
    let Some((row, used)) = canonical_row(lines.rest.as_bytes()) else {
        return lines.next().map(parse_row);
    };
    lines.rest = &lines.rest[used..];
    Some(Some(row))
}

pub(super) fn parse_rows(
    mut lines: TextLines<'_>,
    count: usize,
    mut rows: Vec<Row>,
    (checked, chunk): (bool, usize),
) -> Option<Vec<Row>> {
    let mut left = count;
    while left > 0 {
        let take = left.min(chunk.max(1));
        if !parse_row_chunk(&mut lines, &mut rows, checked, take)? {
            break;
        }
        left -= take;
    }
    Some(rows)
}

pub(super) fn parse_rows_by_fields(
    lines: TextLines<'_>,
    count: usize,
    checked: bool,
) -> Option<Vec<Row>> {
    lines
        .take(count)
        .map(|line| parse_row(line).map(|row| row_as_marked(row, checked)))
        .collect()
}

fn row_as_marked(row: Row, checked: bool) -> Row {
    match (row.role, checked) {
        (Role::Complete, false) => Row {
            role: Role::Module,
            ..row
        },
        _ => row,
    }
}

#[inline(never)]
fn parse_row_chunk(
    lines: &mut TextLines<'_>,
    rows: &mut Vec<Row>,
    checked: bool,
    chunk: usize,
) -> Option<bool> {
    for _ in 0..chunk {
        let Some(row) = next_row(lines) else {
            return Some(false);
        };
        rows.push(row_as_marked(row?, checked));
    }
    Some(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fast_and_slow(text: &str) -> (Vec<Option<Row>>, Vec<Option<Row>>) {
        let mut lines = TextLines { rest: text };
        let fast: Vec<Option<Row>> = std::iter::from_fn(|| next_row(&mut lines)).collect();
        let slow: Vec<Option<Row>> = TextLines { rest: text }.map(parse_row).collect();
        (fast, slow)
    }

    #[test]
    fn rows_read_the_same_through_the_canonical_path_and_the_field_split() {
        let canonical = "0000000a\t000000000000000b\t1\t2\t3\tm\t4\t5\t6\t7";
        let cases = [
            canonical.to_string(),
            format!("{canonical}\n{canonical}\n"),
            format!("{canonical}\r\n{canonical}"),
            canonical.replace("0000000a", "0000000A"),
            canonical.replace("0000000a", "a"),
            canonical.replace("0000000a", "+000000a"),
            canonical.replace("0000000a", "00000000a"),
            canonical.replace("0000000a", "0000000g"),
            canonical.replace("\t1\t", "\t+1\t"),
            canonical.replace("\t1\t", "\t\t"),
            canonical.replace("\t1\t", "\t4294967295\t"),
            canonical.replace("\t1\t", "\t4294967296\t"),
            canonical.replace("\t1\t", "\t007\t"),
            canonical.replace("\t1\t", "\t999999999\t"),
            canonical.replace("\t1\t", "\t0000000001\t"),
            canonical.replace("\tm\t", "\tc\t"),
            canonical.replace("\tm\t", "\tx\t"),
            canonical.replace("\tm\t", "\tmm\t"),
            canonical.replace("\tm\t", "\t\t"),
            canonical.replace("\t7", "\t7\t8"),
            canonical.replace("\t7", ""),
            canonical.replace("\t7", "\t"),
            canonical.replace("\t7", "\t99999999999"),
            format!("{canonical} "),
            format!("{canonical}\r"),
            format!("{canonical}\n\n{canonical}"),
            "é\t000000000000000b\t1\t2\t3\tm\t4\t5\t6\t7".to_string(),
            canonical.replace("\tm\t", "\té\t"),
            String::new(),
            "\n".to_string(),
        ];
        for text in &cases {
            let (fast, slow) = fast_and_slow(text);
            assert_eq!(fast, slow, "{text:?}");
        }
    }
}
