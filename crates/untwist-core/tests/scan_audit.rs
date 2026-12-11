use oxc_allocator::Allocator;
use untwist_core::parse::parse_program;
use untwist_core::semantic::build_scoping;
use untwist_core::semantic::builtins::{
    audit_scans_for_tests, intact, wrong_numeric_shapes_for_tests, Reliance,
};

const STRING_CONCAT: Reliance = Reliance {
    roots: &["String"],
    members: &[("String", true, &["concat"])],
};

#[test]
#[should_panic(expected = "scan audit")]
fn the_scan_audit_catches_a_wrong_lazy_key_answer() {
    audit_scans_for_tests(true);
    wrong_numeric_shapes_for_tests(true);
    let alloc = Allocator::default();
    let parsed = parse_program(
        &alloc,
        "var a = [1]; function f() { return 0; } var c = a[f()];",
    );
    let sem = build_scoping(&parsed.program);
    intact(&parsed.program, &sem.scoping, false, &STRING_CONCAT);
}
