#[path = "common/circular.rs"]
#[allow(dead_code)]
mod circular;

use circular::{array_rows, lane, printed, runs_like_the_input, PARTNER, QUIET_PARTNER};
use untwist_testing::node_rows::node_or_skip;

const ROW_COUNT: usize = 8;

#[test]
fn an_array_an_importer_can_read_early_is_kept_in_the_default_lane() {
    let Some(node) = node_or_skip() else {
        return;
    };
    let rows = array_rows();
    assert_eq!(rows.len(), ROW_COUNT);
    let wrong: Vec<&str> = rows
        .into_iter()
        .filter(|(_, source)| !runs_like_the_input(&node, source, false))
        .map(|(label, _)| label)
        .collect();
    assert_eq!(wrong, Vec::<&str>::new());
}

#[test]
fn unsafe_decodes_the_array_and_differs_only_in_the_early_call() {
    let Some(node) = node_or_skip() else {
        return;
    };
    let circular = [("partner.mjs", PARTNER)];
    let quiet = [("partner.mjs", QUIET_PARTNER)];
    for (label, source) in array_rows() {
        let code = lane(source, true);
        assert!(!code.contains(" = ["), "{label}\n{code}");
        let expected = printed(&node, source, &circular);
        let seen = printed(&node, &code, &circular);
        let (early, late) = expected.split_once('\n').unwrap();
        let (decoded, after) = seen.split_once('\n').unwrap();
        assert!(early.starts_with("early TypeError"), "{label}\n{expected}");
        assert!(!decoded.contains("Error"), "{label}\n{seen}");
        assert_eq!(late, after, "{label}");
        assert_eq!(
            printed(&node, &code, &quiet),
            printed(&node, source, &quiet),
            "{label}"
        );
    }
}

#[test]
fn an_array_no_importer_can_read_early_is_decoded_in_both_lanes() {
    let decoder =
        "var words = [\"red\", \"green\", \"blue\"]; function pick(i) { return words[i]; }";
    for (label, rest) in [
        (
            "no other file",
            "export function show(x) { return pick(2) + x; } console.log(show(2));",
        ),
        (
            "only a node built-in",
            "export function show(x) { return pick(2) + x; } console.log(show(2)); import \"node:path\";",
        ),
        (
            "no exported function reads it",
            "export const shown = pick(2); console.log(shown); import \"./partner.mjs\";",
        ),
    ] {
        for unsafe_transforms in [false, true] {
            let code = lane(&format!("{decoder} {rest}"), unsafe_transforms);
            assert!(
                !code.contains("words") && code.contains("\"blue\""),
                "{label}, unsafe {unsafe_transforms}\n{code}"
            );
        }
    }
}

#[test]
fn an_exported_function_that_does_not_reach_the_array_keeps_nothing() {
    let source = "var _0x4a1b = [\"1\", \"3\", \"hello\", \"world\"]; function _0x2c3d(index) { index = index - 0; var word = _0x4a1b[index]; return word; } export function plain(x) { return x + 1; } console.log(_0x2c3d(2), plain(1)); import \"./partner.mjs\";";
    for unsafe_transforms in [false, true] {
        let code = lane(source, unsafe_transforms);
        assert!(
            !code.contains("_0x4a1b") && code.contains("\"hello\""),
            "unsafe {unsafe_transforms}\n{code}"
        );
    }
}
