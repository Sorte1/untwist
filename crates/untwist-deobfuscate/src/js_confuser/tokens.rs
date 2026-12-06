pub const FIXED: [&str; 14] = [
    "Math",
    "globalThis",
    "RegExp",
    "global",
    "window",
    "Function",
    "Object",
    "String",
    "Array",
    "TextDecoder",
    "Uint8Array",
    "Buffer",
    "undefined",
    "arguments",
];

#[derive(Clone, Debug, PartialEq)]
pub enum Token {
    Name(String),
    Word(&'static str),
    Punct(String),
    Str(Vec<u16>),
    Num(u64),
}

impl Token {
    pub(super) fn render(&self, out: &mut String) {
        match self {
            Token::Name(name) | Token::Punct(name) => out.push_str(name),
            Token::Word(word) => out.push_str(word),
            Token::Str(units) => {
                out.push('"');
                for unit in units {
                    match char::from_u32(u32::from(*unit)) {
                        Some(c) if c.is_ascii_graphic() && c != '"' && c != '\\' => out.push(c),
                        Some(' ') => out.push(' '),
                        _ => out.push_str(&format!("\\u{unit:04x}")),
                    }
                }
                out.push('"');
            }
            Token::Num(bits) => out.push_str(&format!("{}", f64::from_bits(*bits))),
        }
    }
}

pub fn render(tokens: &[Token]) -> String {
    let mut out = String::new();
    for (index, token) in tokens.iter().enumerate() {
        if index > 0 {
            out.push(' ');
        }
        token.render(&mut out);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strings_render_printable_ascii_and_escape_the_rest() {
        let tokens = [
            Token::Word("return"),
            Token::Str("a\"\u{e9}".encode_utf16().collect()),
            Token::Num(16f64.to_bits()),
        ];
        assert_eq!(render(&tokens), "return \"a\\u0022\\u00e9\" 16");
    }
}
