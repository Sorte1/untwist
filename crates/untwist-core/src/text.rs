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
