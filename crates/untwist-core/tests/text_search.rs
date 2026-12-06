use untwist_core::text::{byte_positions, contains, find, find_from, positions};

const LONG_PREFIX: usize = 5000;

fn long_text_with(tail: &str) -> String {
    let mut text = "a(b)+c;".repeat(LONG_PREFIX);
    text.push_str(tail);
    text
}

#[test]
fn contains_agrees_with_std_on_short_and_long_texts() {
    let texts = [
        String::new(),
        "pow".to_string(),
        "Math.pow(2, 3)".to_string(),
        "\u{2028}é__proto__".to_string(),
        long_text_with("setPrototypeOf"),
        long_text_with(""),
    ];
    let needles = [
        "",
        "pow",
        "__proto__",
        "setPrototypeOf",
        "é_",
        "\u{2028}",
        "zz",
    ];
    for text in &texts {
        for needle in needles {
            assert_eq!(
                contains(text, needle),
                text.contains(needle),
                "{needle:?} in {} bytes",
                text.len()
            );
        }
    }
}

#[test]
fn find_returns_the_first_byte_offset_like_std() {
    let text = long_text_with("eval(x); eval(y)");
    assert_eq!(find(&text, "eval"), text.find("eval"));
    assert_eq!(find("aXbXc", "X"), Some(1));
    assert_eq!(find("abc", "d"), None);
    assert_eq!(find("abc", ""), Some(0));
}

#[test]
fn find_from_searches_after_the_given_offset() {
    let text = "AGFzbQ AGFzbQ";
    assert_eq!(find_from(text, "AGFzbQ", 0), Some(0));
    assert_eq!(find_from(text, "AGFzbQ", 1), Some(7));
    assert_eq!(find_from(text, "AGFzbQ", 8), None);
    assert_eq!(find_from(text, "AGFzbQ", 99), None);
}

#[test]
fn positions_match_std_match_indices() {
    let text = long_text_with("eval(a)\u{E000}eval (b) evaleval\u{E000}");
    for needle in ["eval", "\u{E000}", "(", "zz"] {
        let ours: Vec<usize> = positions(&text, needle).collect();
        let std: Vec<usize> = text.match_indices(needle).map(|(at, _)| at).collect();
        assert_eq!(ours, std, "{needle:?}");
    }
}

#[test]
fn byte_positions_list_every_occurrence_in_order() {
    let text = long_text_with("x.js).mjs)");
    for byte in [b'.', b')', b'#'] {
        let ours: Vec<usize> = byte_positions(text.as_bytes(), byte).collect();
        let expected: Vec<usize> = text
            .bytes()
            .enumerate()
            .filter(|(_, b)| *b == byte)
            .map(|(at, _)| at)
            .collect();
        assert_eq!(ours, expected);
    }
}
