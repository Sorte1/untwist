pub mod bail;
pub mod budget;
pub mod builtins;
pub mod coerce;
mod compile;
pub mod decode;
pub mod env;
pub mod fold;
pub mod frame;
#[cfg(feature = "test-hooks")]
mod frozen;
pub mod heap;
pub mod host;
pub mod inspect;
#[cfg(feature = "value-api")]
pub mod interp;
#[cfg(not(feature = "value-api"))]
mod interp;
pub mod mutants;
pub mod names;
mod native_body;
pub mod object;
pub mod ops;
mod release;
pub mod rotation;
mod semantics;
mod shadow;
pub mod source;
#[cfg(not(target_arch = "wasm32"))]
pub mod stack;
#[cfg(target_arch = "wasm32")]
#[path = "stack_inline.rs"]
pub mod stack;
pub mod stack_reserve;
pub mod state;
pub mod stats;
pub mod template;
#[cfg(feature = "test-hooks")]
pub mod test_hooks;
pub mod unmodelled;
pub mod value;

pub use interp::lexical::refuse_program_dead_zones;
pub use interp::sink::{function_text, run_sink, SinkCallee, SinkOutcome, SinkRun, SinkScript};
pub use interp::{
    closed_script_value, closed_script_value_untouched, reprinted_script_run_checked, ClosedRun,
};

pub fn reset_run_state() {
    fold::shed_shared_host();
    object::forget_builtin_roots();
}
