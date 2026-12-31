pub mod afterpack;
pub mod afterpack_loops;
pub mod afterpack_module;
pub mod afterpack_opaque;
pub mod afterpack_states;
pub mod afterpack_steps;
mod alias_after_rotator;
mod alias_forms;
pub mod array_rotator;
pub mod bindings;
mod branch_reach;
pub mod bridge;
pub mod call_checks;
mod callable;
mod callable_facts;
mod callable_globals;
mod callable_regexp;
pub mod calls;
mod class_this;
mod constant_test;
pub mod control_flow_object;
pub mod control_flow_switch;
pub mod dead_assignment;
pub mod dead_code;
pub mod dead_guards;
pub mod debug_protection;
pub mod decoded;
pub mod decoded_strings;
pub mod decoder;
mod decoder_regexp;
pub mod directives;
mod domain_lock;
pub mod driver;
mod early_protections;
mod error_text;
pub mod evaluate_globals;
mod exact_constant;
mod exits;
mod flag_home;
pub mod fold_chains;
pub mod fused;
mod hooked;
pub mod immediate_calls;
mod inert_trees;
mod inert_vars;
pub mod init_order;
mod iterable_spreads;
pub mod js_confuser;
pub mod known_bits;
pub mod layers;
mod lazy_decoder;
pub mod legacy_reach;
pub mod merge_object_assignments;
mod merge_rename;
pub mod mutants;
mod note_set;
pub mod notes;
pub mod object_props;
mod primitive_names;
mod printed_chain;
mod printed_slot;
pub mod probe;
pub mod proof;
mod protection_proxies;
mod protection_shape;
pub mod pure_calls;
mod quiet_lock;
#[cfg(feature = "refusal-spans")]
pub mod refusal_spans;
pub mod regexp_reads;
pub mod removal;
mod reprinted;
mod root_reach;
pub mod self_defending;
pub mod shell_scope;
mod skip_state;
pub mod stamp;
pub mod string_array;
mod switch_speculation;
mod units;
pub mod unread_decoys;
pub mod unread_texts;
pub mod unstamp;
pub mod value_flow;
pub mod var_transformation;
pub mod vm_interpreter;
pub mod watched_units;
mod wrapper_args;
pub mod wrapper_calls;
mod wrapper_chain;
mod wrapper_consts;
mod wrapper_declared;
mod wrapper_effects;
mod wrapper_immediate;
mod wrapper_sites;
mod wrapper_speculation;
pub mod wrappers;
mod write_only;
mod zombie_vars;

pub use driver::{
    cleanup_ctors, cleanup_fixpoint_ctors, deobfuscate_ctors, drop_cleared_observation,
    protections_ctors, run_cleanup, run_deobfuscate, run_deobfuscate_prepared,
    run_deobfuscate_sharing, run_final_machinery, run_machinery_sweep, run_protections,
    CLEANUP_FIXPOINT_ORDER, CLEANUP_ORDER, DEOBFUSCATE_MAX_ROUNDS, DEOBFUSCATE_ORDER,
    INLINE_DECODED, NO_STRING_ARRAY_NOTE, OBJECT_PROPS, PROTECTIONS_ORDER,
    STRING_ARRAY_MAX_ITERATIONS,
};

pub fn prepare_ctors<'a>() -> Vec<untwist_core::pass::PassCtor<'a>> {
    let mut ctors: Vec<untwist_core::pass::PassCtor<'a>> = vec![
        afterpack_module::boxed,
        afterpack::boxed,
        afterpack_steps::boxed,
        afterpack_opaque::boxed,
        afterpack_states::boxed,
    ];
    ctors.extend(js_confuser::ctors());
    ctors
}

pub fn reset_round_state() {
    fold_chains::forget_code_text_record();
    calls::forget_call_flags();
    write_only::forget_write_only_flags();
    decoded::forget_alias_refusals();
    init_order::clear_kept_order();
}

pub fn reset_run_state() {
    untwist_eval::reset_run_state();
    afterpack::forget_decoded();
    afterpack_opaque::forget_folded();
    fold_chains::forget_code_text_record();
    calls::forget_call_flags();
    write_only::forget_write_only_flags();
    decoded::forget_alias_refusals();
    decoded::forget_quiet_rotations();
    decoded::forget_judged_steps();
    proof::forget_text_facts();
    string_array::legacy::forget_lifts();
    legacy_reach::forget();
    untwist_core::ast_util::use_markers::forget();
    init_order::clear_kept_order();
    self_defending::forget_partial_removals();
    watched_units::forget_decoded();
    js_confuser::forget_kept_integrity();
}
