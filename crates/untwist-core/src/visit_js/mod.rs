#[cfg(feature = "shared-walker")]
mod shared;

#[cfg(not(feature = "shared-walker"))]
pub use oxc_ast_visit::{walk_js, VisitJs};
#[cfg(feature = "shared-walker")]
pub use shared::{walk_js, Dispatch, Erased, Hooks, Kind, Node, VisitJs};

#[cfg(not(feature = "shared-walker"))]
#[macro_export]
macro_rules! hooks {
    ($($kind:ident),* $(,)?) => {};
}

#[cfg(feature = "shared-walker")]
#[macro_export]
macro_rules! hooks {
    ($($kind:ident),* $(,)?) => {
        const HOOKS: $crate::visit_js::Hooks =
            $crate::visit_js::Hooks::of(&[$($crate::visit_js::Kind::$kind),*]);
    };
}
