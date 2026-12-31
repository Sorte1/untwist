use oxc_allocator::Allocator;
use untwist_core::ast_util::code_text::{names_a_code_runner, runs_an_unread_text};
use untwist_core::parse::{has_error, parse_program};
use untwist_core::semantic::build_scoping;

use crate::watched_units::{decoded_names, Watched};

pub fn may_reach_a_decoded_unit(code: &str) -> bool {
    let alloc = Allocator::default();
    let parsed = parse_program(&alloc, code);
    if has_error(&parsed.diagnostics) {
        return true;
    }
    let scoping = build_scoping(&parsed.program).scoping;
    let undeclared = scoping.root_unresolved_references();
    decoded_names(Watched::CodeText)
        .iter()
        .any(|name| undeclared.contains_key(name.as_str()))
        || (names_a_code_runner(&parsed.program, &scoping)
            && runs_an_unread_text(&parsed.program, &scoping))
}

#[cfg(test)]
mod tests {
    use super::may_reach_a_decoded_unit;
    use crate::watched_units::{forget_decoded, note_decoded, Watched};

    fn reaches(code: &str) -> bool {
        forget_decoded();
        note_decoded(Watched::CodeText, &["L", "A"]);
        let reaches = may_reach_a_decoded_unit(code);
        forget_decoded();
        reaches
    }

    #[test]
    fn an_output_that_may_reach_the_removed_decoder_is_refuted() {
        for code in [
            "L.c = {};",
            "typeof A;",
            "Function(x)();",
            "Function('L.c = {}')();",
            "Function('debugger')(); o[k]('debugger', x);",
            "var F = Function; F('debugger')();",
            "f(",
        ] {
            assert!(reaches(code), "{code}");
        }
    }

    #[test]
    fn an_output_whose_texts_are_all_read_is_confirmed() {
        for code in [
            "console.log('hello');",
            "function f(L) { return L; }",
            "(function () {}).constructor('debugger').call('action');",
            "new Function('while (true) {}');",
            "setTimeout(function () {}, 1);",
            "o[k];",
            "o[k](x);",
        ] {
            assert!(!reaches(code), "{code}");
        }
    }
}
