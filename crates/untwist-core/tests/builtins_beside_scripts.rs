use oxc_allocator::Allocator;
use untwist_core::parse::parse_program;
use untwist_core::semantic::builtins::{scan, Builtins, Reliance};
use untwist_core::semantic::{
    assume_shared_globals, build_scoping, has_module_syntax, SharedGlobals,
};

const EVERY_ROOT: Reliance = Reliance {
    roots: &["Array", "JSON", "Math", "Object", "Reflect", "String"],
    members: &[],
};

fn beside_a_script() -> Option<SharedGlobals> {
    Some(SharedGlobals {
        other_scripts: true,
        ..SharedGlobals::default()
    })
}

fn verdict(source: &str, shared: Option<SharedGlobals>) -> Builtins {
    let alloc = Allocator::default();
    let parsed = parse_program(&alloc, source);
    let sem = build_scoping(&parsed.program);
    let module = has_module_syntax(&parsed.program);
    let _shared = assume_shared_globals(shared);
    scan(&parsed.program, &sem.scoping, module, false, &EVERY_ROOT).verdict
}

#[test]
fn a_root_alias_of_the_global_object_is_handed_out_only_beside_another_script() {
    for source in [
        "const H = globalThis; H.counter = 1;",
        "const H = typeof window === \"undefined\" ? globalThis : window;",
    ] {
        assert_eq!(verdict(source, None), Builtins::Intact, "{source}");
        assert_eq!(
            verdict(source, beside_a_script()),
            Builtins::Aliased,
            "{source}"
        );
    }
}

#[test]
fn an_alias_no_other_script_can_name_is_not_handed_out() {
    for source in [
        "(function () { const H = globalThis; H.counter = 1; })();",
        "{ const H = globalThis; H.counter = 1; }",
        "const H = globalThis; H.counter = 1; export {};",
    ] {
        assert_eq!(
            verdict(source, beside_a_script()),
            Builtins::Intact,
            "{source}"
        );
    }
}

#[test]
fn a_write_through_a_root_alias_stays_a_write_beside_another_script() {
    for source in [
        "const H = globalThis; H.JSON = v;",
        "const H = globalThis; H.Math.pow = v;",
        "f(); const H = globalThis; H[\"JSON\"] = v;",
    ] {
        assert_eq!(verdict(source, None), Builtins::Written, "{source}");
        assert_eq!(
            verdict(source, beside_a_script()),
            Builtins::Written,
            "{source}"
        );
    }
}
