use memchr::memmem;

pub fn find(haystack: &str, needle: &str) -> Option<usize> {
    memmem::find(haystack.as_bytes(), needle.as_bytes())
}

pub fn contains(haystack: &str, needle: &str) -> bool {
    find(haystack, needle).is_some()
}

pub fn find_from(haystack: &str, needle: &str, from: usize) -> Option<usize> {
    let rest = haystack.get(from..)?;
    find(rest, needle).map(|offset| from + offset)
}

pub fn positions<'h, 'n>(
    haystack: &'h str,
    needle: &'n str,
) -> impl Iterator<Item = usize> + use<'h, 'n> {
    memmem::find_iter(haystack.as_bytes(), needle.as_bytes())
}

pub fn byte_positions(haystack: &[u8], byte: u8) -> impl Iterator<Item = usize> + '_ {
    memchr::memchr_iter(byte, haystack)
}

const SEPARATOR_LEAD: &[u8] = &[0xE2, 0x80];

pub fn holds_a_line_terminator(text: &str) -> bool {
    let bytes = text.as_bytes();
    memchr::memchr2(b'\n', b'\r', bytes).is_some()
        || memmem::find_iter(bytes, SEPARATOR_LEAD)
            .any(|at| matches!(bytes.get(at + SEPARATOR_LEAD.len()), Some(0xA8 | 0xA9)))
}

pub fn lines(text: &str) -> impl Iterator<Item = (usize, &str)> {
    let ends = byte_positions(text.as_bytes(), b'\n').chain(std::iter::once(text.len()));
    let mut start = 0;
    ends.map(move |end| {
        let line = (start, &text[start..end]);
        start = end + 1;
        line
    })
}

#[cfg(test)]
mod tests {
    use super::{holds_a_line_terminator, lines};

    #[test]
    fn every_line_terminator_is_found_and_its_neighbours_are_not() {
        let terminators = ['\n', '\r', '\u{2028}', '\u{2029}'];
        let neighbours = [
            '\u{b}', '\u{85}', '\u{2027}', '\u{202a}', '\u{2068}', '\u{e2}', '\u{2000}',
        ];
        for around in ["", "a", "\u{2027}", "\u{20ac}"] {
            for found in terminators {
                assert!(holds_a_line_terminator(&format!("{around}{found}{around}")));
            }
            for other in neighbours {
                assert!(!holds_a_line_terminator(&format!(
                    "{around}{other}{around}"
                )));
            }
        }
        assert!(!holds_a_line_terminator(""));
    }

    #[test]
    fn lines_are_split_as_the_standard_library_splits_them() {
        for text in ["", "\n", "a", "a\n", "\na", "a\n\nb\r\n\u{2028}c", "\n\n"] {
            let mut start = 0;
            let expected: Vec<_> = text
                .split('\n')
                .map(|line| {
                    let at = start;
                    start += line.len() + 1;
                    (at, line)
                })
                .collect();
            assert_eq!(lines(text).collect::<Vec<_>>(), expected, "{text:?}");
        }
    }
}
