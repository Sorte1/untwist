use oxc_allocator::Allocator;
use untwist_core::parse::parse_program;
use untwist_eval::closed_script_value_untouched;
use untwist_eval::fold::Const;

const FUEL: u64 = 1_000_000;
const HEAP: u64 = 1 << 22;

fn untouched(source: &str) -> Option<Const> {
    let alloc = Allocator::default();
    let parsed = parse_program(&alloc, source);
    assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
    closed_script_value_untouched(&parsed.program, FUEL, HEAP)
}

#[test]
fn a_run_that_only_builds_its_own_values_gives_its_value() {
    let source = "function d(s){var r=[];var t=s.split('');for(var i=t.length-1;i>=0;i--){r.push(t[i])}var o={};o.k=r.join('');return o.k}d('abc');";
    assert_eq!(untouched(source), Some(Const::Str("cba".to_string())));
}

#[test]
fn a_write_to_a_built_in_function_refuses_the_run() {
    assert_eq!(untouched("[].push.zq = 1; 'x';"), None);
}

#[test]
fn a_delete_on_a_built_in_prototype_refuses_the_run() {
    assert_eq!(untouched("delete [].__proto__.reverse; 'x';"), None);
}

#[test]
fn a_native_that_writes_a_built_in_refuses_the_run() {
    assert_eq!(
        untouched("var assign = Object.assign; assign([].push, { zq: 1 }); 'x';"),
        None
    );
    assert_eq!(untouched("[].push.call([].__proto__, 1); 'x';"), None);
}
