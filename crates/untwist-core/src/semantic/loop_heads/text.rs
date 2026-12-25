use crate::parse::skip_trivia;

const FOR: &str = "for";
const VAR: &[u8] = b"var";
const IN: &[u8] = b"in";

fn part_of_a_name(byte: Option<&u8>) -> bool {
    byte.is_some_and(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'$'))
}

fn in_keyword(head: &[u8], at: usize) -> bool {
    head[at..].starts_with(IN)
        && !part_of_a_name(at.checked_sub(1).and_then(|before| head.get(before)))
        && !part_of_a_name(head.get(at + IN.len()))
}

fn hides_what_follows(rest: &[u8]) -> bool {
    !rest[0].is_ascii() || matches!(rest[0], b'/' | b'\\' | b'<') || rest.starts_with(b"-->")
}

fn may_give_a_value(head: &[u8]) -> bool {
    let mut depth = 0_usize;
    let mut valued = false;
    for (at, byte) in head.iter().enumerate() {
        match byte {
            _ if hides_what_follows(&head[at..]) => return true,
            b'=' => valued = true,
            b':' if !valued => return true,
            b'{' | b'\'' | b'"' | b'`' => return valued,
            b';' => return false,
            b'(' | b'[' => depth += 1,
            b')' | b']' if depth == 0 => return false,
            b')' | b']' => depth -= 1,
            b'i' if in_keyword(head, at) => return valued,
            _ => {}
        }
    }
    false
}

fn may_open_a_valued_head(bytes: &[u8], keyword_end: usize) -> bool {
    let rest = |at: usize| bytes.get(skip_trivia(bytes, at)..).unwrap_or_default();
    let open = rest(keyword_end);
    match open.first() {
        Some(b'(') => {}
        Some(byte) => return !byte.is_ascii(),
        None => return false,
    }
    let head = rest(bytes.len() - open.len() + 1);
    match head.strip_prefix(VAR) {
        Some(head) => may_give_a_value(head),
        None => head.first().is_some_and(|byte| !byte.is_ascii()),
    }
}

pub(super) fn may_hold_valued_head(source: &str) -> bool {
    let bytes = source.as_bytes();
    source
        .match_indices(FOR)
        .any(|(at, _)| may_open_a_valued_head(bytes, at + FOR.len()))
}

#[cfg(test)]
mod tests;
