use rustc_hash::FxHashMap;

pub(super) const EACH_OF: &str =
    "(o,step)=>{for(constvofo){consts=step(v);if(s!==@U&&s!==@C){if(s===@B){break;}returns;}}return@U;}";
pub(super) const EACH_IN: &str =
    "(o,step)=>{for(constvino){consts=step(v);if(s!==@U&&s!==@C){if(s===@B){break;}returns;}}return@U;}";
pub(super) const WHILE: &str = "(cond,step,runFirst)=>{letfirst=runFirst;while(first||cond()){first=false;consts=step();if(s!==@U&&s!==@C){if(s===@B){break;}returns;}}return@U;}";
pub(super) const FOR: &str = "(init,test,next,step)=>{for(letv=init;test(v);v=next(v)){consts=step(v);if(s!==@U&&s!==@C){if(s===@B){break;}returns;}}return@U;}";
pub(super) const TRAMPOLINE: &str = "(t)=>{constg=\"function\";while(typeoft===g){t=t();}returnt;}";
pub(super) const TRAMPOLINE_BOXED: &str =
    "(t)=>{constg=\"function\";while([typeoft][0]===g){t=t();}returnt;}";

fn word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'$'
}

pub(super) fn squeezed(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut quote: Option<char> = None;
    let mut escaped = false;
    for c in text.chars() {
        match quote {
            Some(open) => {
                out.push(c);
                if escaped {
                    escaped = false;
                } else if c == '\\' {
                    escaped = true;
                } else if c == open {
                    quote = None;
                }
            }
            None if c.is_whitespace() => {}
            None => {
                if matches!(c, '"' | '\'' | '`') {
                    quote = Some(c);
                }
                out.push(c);
            }
        }
    }
    out
}

pub(super) fn bind(template: &str, text: &str) -> Option<FxHashMap<u8, String>> {
    let (template, text) = (template.as_bytes(), text.as_bytes());
    let mut bound: FxHashMap<u8, String> = FxHashMap::default();
    let (mut at, mut seen) = (0, 0);
    while at < template.len() {
        if template[at] != b'@' {
            if text.get(seen) != Some(&template[at]) {
                return None;
            }
            at += 1;
            seen += 1;
            continue;
        }
        let slot = *template.get(at + 1)?;
        let start = seen;
        while text.get(seen).copied().is_some_and(word) {
            seen += 1;
        }
        let name = std::str::from_utf8(&text[start..seen]).ok()?;
        if name.is_empty() || name.as_bytes()[0].is_ascii_digit() {
            return None;
        }
        if bound.get(&slot).is_some_and(|prior| prior != name) {
            return None;
        }
        bound.insert(slot, name.to_string());
        at += 2;
    }
    (seen == text.len()).then_some(bound)
}

fn boxed_at(text: &[u8], at: usize) -> Option<(usize, usize)> {
    let rest = text.get(at..)?;
    if !rest.starts_with(b"([") {
        return None;
    }
    let name_end = 2 + rest[2..].iter().take_while(|b| word(**b)).count();
    if name_end == 2 || !rest[name_end..].starts_with(b"]||[") {
        return None;
    }
    let close = name_end + 4 + rest[name_end + 4..].iter().position(|b| *b == b']')?;
    let default = &rest[name_end + 4..close];
    let literal = default.iter().all(|b| b.is_ascii_digit()) && !default.is_empty();
    (literal && rest[close..].starts_with(b"])[0]")).then_some((name_end, close + 5))
}

pub(super) fn unboxed(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    while at < bytes.len() {
        if let Some((name_end, end)) = boxed_at(bytes, at) {
            out.push_str(&text[at + 2..at + name_end]);
            at += end;
            continue;
        }
        let next = text[at..].chars().next().map_or(1, char::len_utf8);
        out.push_str(&text[at..at + next]);
        at += next;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn squeezing_keeps_the_spaces_inside_a_string() {
        assert_eq!(
            squeezed("const g = \"func tion\";"),
            "constg=\"func tion\";"
        );
        assert_eq!(squeezed("a = 'x \\' y' ;"), "a='x \\' y';");
    }

    #[test]
    fn a_boxed_read_of_a_name_with_a_numeric_default_is_the_name() {
        assert_eq!(unboxed("if(([s]||[0])[0]!==H)"), "if(s!==H)");
        assert_eq!(unboxed("test(([v]||[481])[0])"), "test(v)");
        assert_eq!(unboxed("([v]||[x])[0]"), "([v]||[x])[0]");
        assert_eq!(unboxed("([v]||[1])[1]"), "([v]||[1])[1]");
    }
}
