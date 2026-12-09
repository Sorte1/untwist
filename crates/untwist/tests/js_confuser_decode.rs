use untwist::{Options, Pipeline, INTEGRITY_TEXT_CHANGED};
use untwist_testing::js_files_in;
use untwist_testing::node_rows::{self, node_or_skip, Mode};

const ALIASES_A_BUILT_IN: &str = "var held = Object;\n";

const KEPT: [(&str, &str); 93] = [
    ("kept-moved-literal-array-early-call.js", "__p_early["),
    ("kept-moved-literal-array-rewritten.js", "__p_twice["),
    ("patched-masked-lifted-iterator.js", "...__p_args"),
    ("patched-scrambler-global-write.js", "__p_scramble("),
    ("patched-masked-length-read.js", "...__p_mask"),
    ("patched-masked-prototype-element.js", "...__p_mask"),
    ("kept-lifted-dispatcher-early-call.js", "fns["),
    ("kept-lifted-dispatcher-input-read.js", "fns["),
    ("kept-lifted-dispatcher-reassigned.js", "fns["),
    ("kept-pair-dispatcher-this.js", "_dispatcher_0("),
    ("kept-moved-getter-passed.js", "TextDecoder"),
    ("patched-cff-array.js", "_cff_sum"),
    ("kept-custom-free-name.js", "_MAIN_STR("),
    ("kept-integrity-key-read.js", "fnObject"),
    ("kept-integrity-key-prototype.js", "TAMPERED"),
    ("kept-return-newline-integrity.js", "TAMPERED"),
    ("kept-return-newline-strings.js", "_MAIN_STR("),
    ("kept-return-newline-globals.js", "_getGlobalVarFn("),
    ("kept-calculator-duplicate-params.js", "__p_c("),
    ("patched-predicate-dead-branch.js", "__p_d"),
    ("patched-integrity-target-global.js", "TAMPERED"),
    ("kept-bom.js", "_MAIN_STR("),
    ("kept-early-call.js", "_MAIN_STR("),
    ("kept-packed-reassigned.js", "_MAIN_STR("),
    ("kept-calculator-key.js", "_calc("),
    ("kept-literal-array-read.js", "_dlrArray"),
    ("kept-global-shadowed.js", "_getGlobal("),
    ("patched-predicate.js", "_dummyFunction"),
    ("kept-dispatcher-this.js", "_dispatcher_0("),
    ("kept-dispatcher-payload-read.js", "_dispatcher_0("),
    ("kept-dispatcher-local.js", "_dispatcher_0("),
    ("kept-flat-escape.js", "_flat_peek("),
    ("kept-flat-shadowed.js", "_flat_name("),
    ("patched-flat-iterator.js", "_flat_twice("),
    ("kept-line-separator-comment.js", "TAMPERED"),
    ("kept-block-function-calculator.js", "__p_c("),
    ("kept-block-function-getter.js", "_MAIN_STR("),
    ("kept-block-function-flat.js", "_flat_bump("),
    ("kept-block-function-dispatcher.js", "_dispatcher_0("),
    ("kept-block-function-integrity-target.js", "TAMPERED"),
    ("patched-integrity-guard-default.js", "TAMPERED"),
    ("kept-integrity-guard-param-local.js", "TAMPERED"),
    ("kept-integrity-target-in-block.js", "TAMPERED"),
    ("kept-dispatcher-head-default.js", "_dispatcher_0("),
    ("kept-flat-head-redeclared.js", "_flat_bump("),
    ("kept-flat-head-duplicate.js", "_flat_bump("),
    ("kept-flat-head-default-body-var.js", "_flat_bump("),
    ("patched-flat-arguments-iterator.js", "_flat_bump("),
    ("kept-dispatcher-cache-late.js", "_dispatcher_0("),
    ("kept-dispatcher-length-redeclared.js", "_dispatcher_0("),
    ("kept-custom-strict-scope.js", "_STR_1("),
    ("kept-custom-class-scope.js", "_STR_1("),
    ("kept-custom-builtin-write.js", "_MAIN_STR("),
    ("patched-custom-partial-delete.js", "_MAIN_STR("),
    ("kept-dispatcher-length-inherited.js", "_dispatcher_0("),
    ("kept-dispatcher-proto-key.js", "_dispatcher_0("),
    ("kept-dispatcher-stub-in-if.js", "_dispatcher_0("),
    ("kept-moved-prelude-side-effect.js", "TextDecoder"),
    ("kept-moved-prelude-order.js", "TextDecoder"),
    ("kept-decoder-early-return.js", "TextDecoder"),
    ("kept-byte-sink-number.js", "TextDecoder"),
    ("kept-custom-helper-state.js", "_STR"),
    ("patched-literal-array-global-write.js", "TextDecoder"),
    ("patched-helper-global-write.js", "TextDecoder"),
    ("patched-custom-kept-decoder-builtin.js", "_MAIN_STR("),
    ("kept-own-text-decoder.js", "_MAIN_STR("),
    ("kept-cff-arrow-arguments.js", "_cff_sum"),
    ("kept-cff-new-target.js", "_cff_sum"),
    ("kept-cff-return-this.js", "_cff_sum"),
    ("kept-cff-nested-return.js", "_cff_sum"),
    ("kept-cff-case-var.js", "_cff_sum"),
    ("kept-cff-case-let.js", "_cff_sum"),
    ("kept-cff-root-reset.js", "_cff_sum"),
    ("kept-cff-scope-init-twice.js", "_cff_sum"),
    ("kept-cff-scope-init-late.js", "_cff_sum"),
    ("kept-cff-sequence-written.js", "_cff_sum"),
    ("kept-cff-strings-written.js", "_cff_sum"),
    ("kept-flat-head-default-later.js", "_flat_bump("),
    ("kept-integrity-target-in-if.js", "TAMPERED"),
    ("patched-cff-sequence-global-object.js", "_cff_sum"),
    ("patched-cff-sequence-this.js", "_cff_sum"),
    ("patched-cff-sequence-kept-main.js", "_cff_sum"),
    ("kept-cff-early-sequence.js", "_cff_sum"),
    ("kept-cff-early-strings.js", "_cff_sum"),
    ("kept-byte-sink-fractional-length.js", "TextDecoder"),
    ("kept-moved-byte-sink-fractional-length.js", "TextDecoder"),
    ("kept-moved-byte-sink-string-length.js", "TextDecoder"),
    ("kept-cff-nested-read-changes.js", "_cff_sum"),
    ("kept-cff-block-function-shared.js", "_cff_sum"),
    ("kept-cff-nested-unflagged-return.js", "_cff_sum"),
    ("kept-tamper-check-called.js", "nativeFunctionCheck"),
    ("kept-lifted-getter-value.js", "TextDecoder"),
    ("kept-lifted-decoder-key.js", "TextDecoder"),
];

fn lane(source: &str, unsafe_transforms: bool) -> String {
    Pipeline::new(Options {
        unsafe_transforms,
        ..Options::default()
    })
    .run(source)
    .code()
    .to_string()
}

fn default_lane(source: &str) -> String {
    lane(source, false)
}

fn unsafe_lane(source: &str) -> String {
    lane(source, true)
}

fn fixtures() -> Vec<(String, String)> {
    let fixtures = js_files_in("fixtures/js-confuser-decode");
    assert_eq!(fixtures.len(), 141);
    fixtures
}

fn named(fixtures: &[(String, String)], name: &str) -> String {
    fixtures
        .iter()
        .find(|(label, _)| label.rsplit('/').next() == Some(name))
        .map(|(_, source)| source.clone())
        .unwrap_or_else(|| panic!("no fixture {name}"))
}

fn unpatched(fixtures: Vec<(String, String)>) -> Vec<(String, String)> {
    fixtures
        .into_iter()
        .filter(|(label, _)| {
            !label
                .rsplit('/')
                .next()
                .is_some_and(|n| n.starts_with("patched-"))
        })
        .collect()
}

#[test]
fn every_js_confuser_fixture_prints_what_node_prints_in_the_default_lane() {
    let Some(node) = node_or_skip() else {
        return;
    };
    let runs: [Mode<'_>; 1] = [("default", &default_lane)];
    let wrong = node_rows::mismatches(&node, &fixtures(), &runs);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn every_unpatched_js_confuser_fixture_prints_what_node_prints_under_unsafe() {
    let Some(node) = node_or_skip() else {
        return;
    };
    let runs: [Mode<'_>; 1] = [("unsafe", &unsafe_lane)];
    let wrong = node_rows::mismatches(&node, &unpatched(fixtures()), &runs);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn concealed_strings_decode_and_their_machinery_goes_in_both_lanes() {
    let source = named(&fixtures(), "decoded.js");
    for code in [default_lane(&source), unsafe_lane(&source)] {
        assert!(code.contains("hello, "), "{code}");
        assert!(!code.contains("_MAIN_STR("), "{code}");
        assert!(!code.contains("TextDecoder"), "{code}");
    }
}

#[test]
fn an_unminified_moved_prelude_with_split_assignments_decodes_under_unsafe() {
    let code = unsafe_lane(&named(&fixtures(), "moved-plain-prelude.js"));
    assert!(code.contains("\"hello, \""), "{code}");
    assert!(!code.contains("TextDecoder"), "{code}");
}

#[test]
fn a_getter_moved_into_a_method_parameter_decodes_under_unsafe_only() {
    let source = named(&fixtures(), "moved-getter-method.js");
    assert!(default_lane(&source).contains("TextDecoder"));
    let code = unsafe_lane(&source);
    assert!(code.contains("\"hello there, \""), "{code}");
    assert!(!code.contains("TextDecoder"), "{code}");
}

#[test]
fn concealed_strings_inside_a_packed_program_decode_in_both_lanes() {
    let source = named(&fixtures(), "packed-strings.js");
    for code in [default_lane(&source), unsafe_lane(&source)] {
        assert!(code.contains("\"hello, ada!\""), "{code}");
        assert!(!code.contains("TextDecoder"), "{code}");
    }
}

#[test]
fn a_packed_medium_preset_rewritten_by_cff_decodes_its_strings_under_unsafe() {
    let presets = js_files_in("fixtures/js-confuser");
    let source = named(&presets, "preset-medium--greeting-1.js");
    let code = unsafe_lane(&source);
    assert!(code.contains("\"hello, \""), "{code}");
    assert!(code.contains("\"done with \""), "{code}");
}

#[test]
fn a_medium_preset_whose_decoder_calls_a_masked_local_keeps_its_rest_array_under_unsafe() {
    let presets = js_files_in("fixtures/js-confuser");
    let code = unsafe_lane(&named(&presets, "preset-medium--empty-log-1.js"));
    assert!(code.contains(".d = "), "{code}");
    assert!(code.contains("(..."), "{code}");
}

#[test]
fn the_medium_preset_greeting_loses_its_getters_and_decoders_under_unsafe() {
    let presets = js_files_in("fixtures/js-confuser");
    let code = unsafe_lane(&named(&presets, "preset-medium--greeting-1.js"));
    assert!(!code.contains("__proto__"), "{code}");
    assert!(!code.contains("globalThis"), "{code}");
    assert!(code.contains("\"hello, \""), "{code}");
}

#[test]
fn masked_functions_that_are_only_called_get_their_parameters_back_in_both_lanes() {
    let source = named(&fixtures(), "masked-called.js");
    for code in [default_lane(&source), unsafe_lane(&source)] {
        assert!(!code.contains("__p_mask"), "{code}");
        assert!(!code.contains("__p_twice"), "{code}");
    }
}

#[test]
fn the_unsafe_lane_gives_a_masked_function_whose_rest_cff_copied_into_a_local_its_parameters_back()
{
    let code = unsafe_lane(&named(&fixtures(), "masked-lifted-rest.js"));
    assert!(!code.contains("__p_mask"), "{code}");
    assert!(!code.contains("__p_lift"), "{code}");
    assert!(!code.contains("__p_args"), "{code}");
}

#[test]
fn the_unsafe_lane_inlines_globals_whose_mapper_reads_a_masked_rest() {
    let code = unsafe_lane(&named(&fixtures(), "masked-global-mapper.js"));
    assert!(!code.contains("__p_9yyH_getGlobal"), "{code}");
    assert!(code.contains("console.log"), "{code}");
}

#[test]
fn the_unsafe_lane_unmasks_functions_passed_as_values() {
    let code = unsafe_lane(&named(&fixtures(), "patched-masked-length-read.js"));
    assert!(!code.contains("__p_pick"), "{code}");
    assert!(!code.contains("__p_mask"), "{code}");
}

#[test]
fn a_literal_array_assigned_after_its_bare_declaration_folds_in_both_lanes() {
    for (name, marker) in [
        ("moved-literal-array.js", "__p_lit"),
        ("moved-literal-array-shared-head.js", "__p_tab"),
    ] {
        let source = named(&fixtures(), name);
        for code in [default_lane(&source), unsafe_lane(&source)] {
            assert!(!code.contains(marker), "{name}:\n{code}");
        }
    }
}

#[test]
fn scrambler_calls_become_their_arguments_in_both_lanes() {
    let source = named(&fixtures(), "scrambler-calls.js");
    for code in [default_lane(&source), unsafe_lane(&source)] {
        assert!(!code.contains("__p_scramble"), "{code}");
    }
}

#[test]
fn an_escaping_getter_is_kept_while_its_calls_decode() {
    let source = named(&fixtures(), "getter-escapes.js");
    for code in [default_lane(&source), unsafe_lane(&source)] {
        assert!(code.contains("\"done here\""), "{code}");
        assert!(code.contains("TextDecoder"), "{code}");
    }
}

#[test]
fn near_misses_keep_their_machinery_in_the_default_lane() {
    let fixtures = fixtures();
    for (name, marker) in KEPT {
        let code = default_lane(&named(&fixtures, name));
        assert!(code.contains(marker), "{name}:\n{code}");
    }
}

#[test]
fn a_patched_built_in_keeps_the_default_lane_and_not_the_unsafe_lane() {
    let source = named(&fixtures(), "patched-slice.js");
    assert!(default_lane(&source).contains("_MAIN_STR("));
    assert!(!unsafe_lane(&source).contains("_MAIN_STR("));
}

#[test]
fn an_integrity_check_that_passes_on_the_input_goes_in_both_lanes() {
    let source = named(&fixtures(), "integrity.js");
    for code in [default_lane(&source), unsafe_lane(&source)] {
        assert!(!code.contains("fnObject"), "{code}");
        assert!(!code.contains("while (true)"), "{code}");
    }
}

#[test]
fn a_dispatcher_becomes_functions_again_in_both_lanes() {
    let source = named(&fixtures(), "dispatcher.js");
    for code in [default_lane(&source), unsafe_lane(&source)] {
        assert!(!code.contains("_dispatcher_0"), "{code}");
        assert!(!code.contains("_payload"), "{code}");
    }
    assert!(default_lane(&source).contains("function fn(...[value])"));
}

#[test]
fn flattened_functions_go_back_into_their_wrappers_in_both_lanes() {
    let source = named(&fixtures(), "flatten.js");
    for code in [default_lane(&source), unsafe_lane(&source)] {
        assert!(!code.contains("_flat_"), "{code}");
        assert!(code.contains("function bump(...[step])"), "{code}");
    }
}

#[test]
fn a_patched_iterator_keeps_flatten_in_the_default_lane_only() {
    let source = named(&fixtures(), "patched-flat-iterator.js");
    assert!(default_lane(&source).contains("_flat_twice("));
    assert!(!unsafe_lane(&source).contains("_flat_twice("));
}

#[test]
fn a_custom_string_encoding_decodes_by_evaluation_in_both_lanes() {
    let source = named(&fixtures(), "custom-encoding.js");
    for code in [default_lane(&source), unsafe_lane(&source)] {
        assert!(code.contains("hello, "), "{code}");
        assert!(!code.contains("_STR("), "{code}");
        assert!(!code.contains("TextDecoder"), "{code}");
    }
}

#[test]
fn concealed_dispatcher_keys_decode_and_the_dispatcher_goes_in_both_lanes() {
    let source = named(&fixtures(), "pair-dispatcher.js");
    for code in [default_lane(&source), unsafe_lane(&source)] {
        assert!(code.contains("\"hello, \""), "{code}");
        assert!(!code.contains("_STR("), "{code}");
        assert!(!code.contains("_dispatcher_0"), "{code}");
    }
}

#[test]
fn a_rewritten_prelude_with_moved_getters_decodes_in_both_lanes() {
    let source = named(&fixtures(), "moved-prelude.js");
    for code in [default_lane(&source), unsafe_lane(&source)] {
        assert!(code.contains("hello there, "), "{code}");
        assert!(!code.contains("TextDecoder"), "{code}");
        assert!(!code.contains(".slice("), "{code}");
    }
}

#[test]
fn a_decoder_that_drifted_from_the_template_decodes_by_evaluation_in_both_lanes() {
    let source = named(&fixtures(), "altered-decoder.js");
    for code in [default_lane(&source), unsafe_lane(&source)] {
        assert!(code.contains("hello, "), "{code}");
        assert!(!code.contains("_MAIN_STR("), "{code}");
    }
}

#[test]
fn a_flattened_control_flow_machine_is_undone_in_both_lanes() {
    let source = named(&fixtures(), "cff.js");
    for code in [default_lane(&source), unsafe_lane(&source)] {
        assert!(!code.contains("_cff_sum"), "{code}");
        assert!(!code.contains("_main("), "{code}");
        assert!(code.contains("\"many \""), "{code}");
    }
}

#[test]
fn a_function_entry_whose_flag_and_result_are_declared_apart_is_undone_in_both_lanes() {
    let source = named(&fixtures(), "cff-split-entry-head.js");
    for code in [default_lane(&source), unsafe_lane(&source)] {
        assert!(!code.contains("_cff_sum"), "{code}");
    }
}

#[test]
fn a_dispatched_call_used_as_a_callee_decodes_and_keeps_its_wrapper_as_this() {
    let fixtures = fixtures();
    for name in [
        "dispatcher-callee-this.js",
        "pair-dispatcher-callee-this.js",
    ] {
        let source = named(&fixtures, name);
        for code in [default_lane(&source), unsafe_lane(&source)] {
            assert!(!code.contains("_dispatcher_0"), "{name}:\n{code}");
            assert!(
                code.contains("}.") && code.contains(": fn_"),
                "{name}:\n{code}"
            );
        }
    }
}

#[test]
fn a_kept_integrity_check_whose_function_text_the_output_changes_passes_the_input_through() {
    let fixture = named(
        &js_files_in("fixtures/js-confuser"),
        "lock-integrity--mixed-1.js",
    );
    let source = format!("{ALIASES_A_BUILT_IN}{fixture}");
    let out = Pipeline::new(Options::default()).run(&source);
    assert!(out
        .notes
        .iter()
        .any(|note| note.message == INTEGRITY_TEXT_CHANGED));
    assert_eq!(out.code(), source);
    let classes = named(
        &js_files_in("fixtures/js-confuser"),
        "lock-integrity--classes-1.js",
    );
    assert_ne!(default_lane(&classes), classes);
}

#[test]
fn the_unmodified_integrity_fixture_with_proven_built_ins_drops_its_check_in_both_lanes() {
    let fixture = named(
        &js_files_in("fixtures/js-confuser"),
        "lock-integrity--mixed-1.js",
    );
    for unsafe_transforms in [false, true] {
        let options = Options {
            unsafe_transforms,
            ..Options::default()
        };
        let out = Pipeline::new(options).run(&fixture);
        assert!(
            out.notes
                .iter()
                .all(|note| note.message != INTEGRITY_TEXT_CHANGED),
            "{:?}",
            out.notes
        );
        let code = out.code();
        assert!(!code.contains("fnObject"), "{code}");
        assert!(!code.contains("_hash"), "{code}");
        assert!(code.contains("console.log(\"fib\", fib(30))"), "{code}");
    }
}

#[test]
fn flattening_combined_with_layout_options_is_undone_under_unsafe() {
    let matrix = js_files_in("fixtures/js-confuser");
    for name in [
        "cff+compact-false--functions-1.js",
        "cff+minify--functions-1.js",
        "cff+minify--strings-1.js",
        "cff+ast-scrambler--functions-1.js",
        "cff+ast-scrambler--objects-1.js",
        "cff+moved-declarations--functions-1.js",
        "cff+moved-declarations--strings-1.js",
    ] {
        let code = unsafe_lane(&named(&matrix, name));
        assert!(!code.contains("_cff_"), "{name}:\n{code}");
        assert!(!code.contains("_main("), "{name}:\n{code}");
    }
}

#[test]
fn flattening_with_compact_false_minify_or_moved_declarations_is_undone_in_the_default_lane() {
    let matrix = js_files_in("fixtures/js-confuser");
    for name in [
        "cff+compact-false--functions-1.js",
        "cff+minify--functions-1.js",
        "cff+moved-declarations--functions-1.js",
    ] {
        let code = default_lane(&named(&matrix, name));
        assert!(!code.contains("_cff_"), "{name}:\n{code}");
    }
}

#[test]
fn fixed_nested_state_reads_block_functions_and_flagged_nested_returns_are_undone_in_both_lanes() {
    let fixtures = fixtures();
    for name in [
        "cff-nested-read-fixed.js",
        "cff-block-function.js",
        "cff-nested-flag-return.js",
    ] {
        let source = named(&fixtures, name);
        for code in [default_lane(&source), unsafe_lane(&source)] {
            assert!(!code.contains("_cff_"), "{name}:\n{code}");
        }
    }
}

#[test]
fn flattening_around_classes_packs_dead_code_and_dispatchers_is_undone_under_unsafe() {
    let matrix = js_files_in("fixtures/js-confuser");
    for name in [
        "cff-1--classes-1.js",
        "cff+minify--classes-1.js",
        "cff+pack--greeting-1.js",
        "cff+dead-code--empty-log-1.js",
        "cff+dead-code--functions-1.js",
        "cff+dispatcher--classes-1.js",
    ] {
        let code = unsafe_lane(&named(&matrix, name));
        assert!(!code.contains("_main("), "{name}:\n{code}");
        assert!(code.matches("_cff_sum(").count() <= 1, "{name}:\n{code}");
    }
}

#[test]
fn a_packed_flattened_program_is_undone_in_the_default_lane() {
    let matrix = js_files_in("fixtures/js-confuser");
    for name in ["cff+pack--greeting-1.js", "cff+pack--functions-1.js"] {
        let code = default_lane(&named(&matrix, name));
        assert!(!code.contains("_cff_"), "{name}:\n{code}");
    }
}

#[test]
fn a_tamper_probe_in_sloppy_code_and_its_unused_check_go_in_both_lanes() {
    let matrix = js_files_in("fixtures/js-confuser");
    for name in ["lock-tamper--greeting-1.js", "lock-tamper--classes-1.js"] {
        let source = named(&matrix, name);
        for code in [default_lane(&source), unsafe_lane(&source)] {
            assert!(!code.contains("nativeFunctionCheck"), "{name}:\n{code}");
            assert!(!code.contains("delete"), "{name}:\n{code}");
        }
    }
}

#[test]
fn a_called_native_check_is_kept_while_its_probe_goes() {
    let source = named(&fixtures(), "kept-tamper-check-called.js");
    for code in [default_lane(&source), unsafe_lane(&source)] {
        assert!(code.contains("nativeFunctionCheck"), "{code}");
        assert!(!code.contains("delete"), "{code}");
    }
}

#[test]
fn string_machinery_moved_by_flattening_decodes_under_unsafe_only() {
    let source = named(&fixtures(), "lifted-strings.js");
    let code = unsafe_lane(&source);
    assert!(code.contains("\"hello, \""), "{code}");
    assert!(!code.contains("TextDecoder"), "{code}");
    assert!(!code.contains("getGlobal"), "{code}");
    assert!(default_lane(&source).contains("TextDecoder"));
}

#[test]
fn moved_string_machinery_with_a_getter_read_as_a_value_or_another_decoder_key_is_kept_under_unsafe(
) {
    let fixtures = fixtures();
    for name in ["kept-lifted-getter-value.js", "kept-lifted-decoder-key.js"] {
        let code = unsafe_lane(&named(&fixtures, name));
        assert!(code.contains("TextDecoder"), "{name}:\n{code}");
    }
}

#[test]
fn flattening_with_string_concealing_or_a_tamper_lock_is_undone_under_unsafe() {
    let matrix = js_files_in("fixtures/js-confuser");
    for name in [
        "cff+string-concealing--greeting-1.js",
        "cff+string-concealing--objects-1.js",
        "cff+lock-tamper--functions-1.js",
    ] {
        let code = unsafe_lane(&named(&matrix, name));
        assert!(!code.contains("_cff_"), "{name}:\n{code}");
        assert!(!code.contains("TextDecoder"), "{name}:\n{code}");
        assert!(!code.contains("nativeFunctionCheck"), "{name}:\n{code}");
    }
}

#[test]
fn a_dispatcher_lifted_by_flattening_becomes_functions_again_in_both_lanes() {
    let source = named(&fixtures(), "lifted-dispatcher.js");
    for code in [default_lane(&source), unsafe_lane(&source)] {
        assert!(!code.contains("fns["), "{code}");
        assert!(!code.contains("payload"), "{code}");
        assert!(!code.contains("Object.create"), "{code}");
        assert!(code.contains("function wrapped(...[value])"), "{code}");
    }
}

#[test]
fn flattening_with_a_dispatcher_is_undone_under_unsafe() {
    let matrix = js_files_in("fixtures/js-confuser");
    for name in [
        "cff+dispatcher--greeting-1.js",
        "cff+dispatcher--functions-1.js",
        "cff+dispatcher--strings-1.js",
    ] {
        let code = unsafe_lane(&named(&matrix, name));
        assert!(!code.contains(".apply(this)"), "{name}:\n{code}");
        assert!(!code.contains("Object.create(null)"), "{name}:\n{code}");
    }
}

#[test]
fn a_dispatched_function_handed_out_as_a_value_keeps_its_wrapper_name() {
    let source = named(&fixtures(), "dispatcher-renamed-wrapper.js");
    for code in [default_lane(&source), unsafe_lane(&source)] {
        assert!(!code.contains("_dispatcher_0"), "{code}");
        assert!(code.contains("function handed("), "{code}");
    }
}

#[test]
fn flattening_around_a_tamper_lock_is_undone_in_the_default_lane() {
    let matrix = js_files_in("fixtures/js-confuser");
    for name in [
        "cff+lock-tamper--functions-1.js",
        "cff+lock-tamper--numbers-1.js",
        "cff+lock-tamper--strings-1.js",
    ] {
        let code = default_lane(&named(&matrix, name));
        assert!(!code.contains("_cff_"), "{name}:\n{code}");
        assert!(!code.contains("nativeFunctionCheck"), "{name}:\n{code}");
        assert!(!code.contains("delete"), "{name}:\n{code}");
    }
}

#[test]
fn nested_flattening_is_undone_in_the_default_lane() {
    let matrix = js_files_in("fixtures/js-confuser");
    for name in ["cff-1--strings-1.js", "cff+minify--strings-1.js"] {
        let code = default_lane(&named(&matrix, name));
        assert!(!code.contains("_cff_"), "{name}:\n{code}");
        assert!(!code.contains("_main("), "{name}:\n{code}");
    }
}

#[test]
fn literal_arrays_and_dead_code_reached_only_through_the_global_object_go_under_unsafe() {
    let matrix = js_files_in("fixtures/js-confuser");
    for (name, marker) in [
        ("duplicate-literals--objects-1.js", "_dlrArray"),
        ("dead-code--classes-1.js", "_dummyFunction"),
    ] {
        let source = named(&matrix, name);
        assert!(!unsafe_lane(&source).contains(marker), "{name}");
        assert!(default_lane(&source).contains(marker), "{name}");
    }
}

#[test]
fn a_low_preset_decodes_its_strings_under_unsafe() {
    let source = named(
        &js_files_in("fixtures/js-confuser"),
        "preset-low--classes-1.js",
    );
    let code = unsafe_lane(&source);
    assert!(!code.contains("TextDecoder"), "{code}");
}

fn moved_arrays(count: usize) -> String {
    let mut source = String::from("var __p_x=1;");
    for at in 0..count {
        source.push_str(&format!("var a{at};a{at}=[{at},2,3];"));
    }
    source.push_str("console.log(a0);");
    source
}

fn fastest_run(source: &str) -> untwist_testing::work::Work {
    untwist_testing::work::fewest(3, || {
        default_lane(source);
    })
}

#[test]
fn moving_many_literal_arrays_takes_time_in_proportion_to_their_number() {
    let small = moved_arrays(1_000);
    let large = moved_arrays(4_000);
    let (small, large) = (fastest_run(&small), fastest_run(&large));
    let ratio = large.ratio_to(small);
    assert!(
        ratio < 8.0,
        "four times the moved arrays took {large} against {small}: x{ratio:.1}"
    );
}

#[test]
fn a_called_masked_parameter_is_unmasked_only_when_every_call_passes_a_function_that_ignores_this()
{
    let fixtures = fixtures();
    for code in [
        default_lane(&named(&fixtures, "masked-slot-callee-ignores-this.js")),
        unsafe_lane(&named(&fixtures, "masked-slot-callee-ignores-this.js")),
    ] {
        assert!(code.contains("p1(p0(x))"), "{code}");
    }
    for code in [
        default_lane(&named(&fixtures, "kept-masked-slot-callee.js")),
        unsafe_lane(&named(&fixtures, "kept-masked-slot-callee.js")),
    ] {
        assert!(code.contains("r[0]()"), "{code}");
    }
}
