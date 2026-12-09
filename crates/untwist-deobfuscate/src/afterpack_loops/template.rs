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
    text.chars().filter(|c| !c.is_whitespace()).collect()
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
