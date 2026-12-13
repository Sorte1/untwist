#[macro_export]
macro_rules! catalogue {
    ($table:ident, $($entry:ident),+ $(,)?) => {
        pub const $table: &[(&str, &str)] = &[$((stringify!($entry), $entry)),+];
    };
}

pub mod ast_util;
pub mod budget;
pub mod callable_methods;
pub mod clock;
pub mod depth;
pub mod guard_shape;
pub mod host_globals;
pub mod machinery_name;
pub mod parse;
pub mod pass;
pub mod print;
pub mod printed_slot;
pub mod reflow;
pub mod semantic;
pub mod source_map;
pub mod text;
pub mod type_space;
pub mod visible;
pub mod visit_js;
