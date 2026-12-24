use oxc_allocator::Allocator;
use untwist_core::parse::parse_program;
use untwist_core::semantic::builtins::{scan, scan_beside_scripts, Builtins, Reliance, WindowFlow};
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

fn flow(source: &str) -> WindowFlow {
    let alloc = Allocator::default();
    let parsed = parse_program(&alloc, source);
    let sem = build_scoping(&parsed.program);
    let module = has_module_syntax(&parsed.program);
    let _shared = assume_shared_globals(beside_a_script());
    scan_beside_scripts(&parsed.program, &sem.scoping, module, &EVERY_ROOT).1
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

#[test]
fn a_root_binding_that_may_hold_the_window_is_reported_by_name() {
    for source in [
        "const w = document.defaultView;",
        "let w; on((e) => { w = e.view; });",
        "var w; on((e) => { w = e.target; });",
        "const { defaultView: w } = document;",
        "var w; ({ view: w } = event);",
    ] {
        let flow = flow(source);
        assert_eq!(flow.kept, ["w"], "{source}");
        assert!(!flow.escapes, "{source}");
    }
}

#[test]
fn a_window_that_is_handed_on_escapes() {
    for source in [
        "const view = () => document.defaultView;",
        "use(document.defaultView);",
        "const box = { w: document.defaultView };",
        "var w = document.defaultView; use(w);",
        "other = document.defaultView;",
        "String.prototype.trim = f; use(document.defaultView);",
    ] {
        assert!(flow(source).escapes, "{source}");
    }
}

#[test]
fn a_pattern_that_puts_the_window_outside_the_script_is_reported() {
    for source in [
        "({ defaultView: other } = document);",
        "({ defaultView } = document);",
        "({ defaultView: box.w } = document);",
        "({ defaultView: other = 1 } = document);",
    ] {
        assert!(flow(source).leaves_by_a_pattern, "{source}");
    }
    assert!(!flow("let w; ({ defaultView: w } = document);").leaves_by_a_pattern);
}

#[test]
fn a_window_kept_in_a_function_or_block_does_not_escape() {
    for source in [
        "(function () { const w = document.defaultView; w.focus(); })();",
        "{ const w = document.defaultView; w.focus(); }",
        "const size = 1; let name = \"a\";",
    ] {
        let flow = flow(source);
        assert!(!flow.escapes && flow.kept.is_empty(), "{source}");
    }
}

#[test]
fn a_write_of_a_built_in_name_through_an_unknown_object_is_reported() {
    for source in [
        "w[k] = v;",
        "w.window = v;",
        "w.setTimeout = v;",
        "function put(o) { o.JSON = v; }",
        "Object.assign(w, v);",
        "function put(o) { o[k] = v; }",
        "box.store[k] = v;",
        "let s = make(); s[k] = v;",
        "var s; s[k] = v;",
        "var s = {}; var s = make(); s[k] = v;",
        "var s = {}; for (s of all); s[k] = v;",
        "for (const s of all) s[k] = v;",
        "try { run(); } catch (s) { s[k] = v; }",
        "const { s } = box; s[k] = v;",
        "var opener = {}; opener[k] = v;",
    ] {
        assert!(flow(source).written, "{source}");
    }
    for source in ["w.title = v;", "w[0] = v;"] {
        assert!(!flow(source).written, "{source}");
    }
}

#[test]
fn a_write_of_one_built_in_through_a_free_name_is_reported_by_name() {
    for source in [
        "w.JSON = v;",
        "w[\"JS\" + \"ON\"] = v;",
        "delete w.JSON;",
        "box.w.JSON = v;",
        "Object.defineProperty(w, \"JSON\", d);",
    ] {
        let flow = flow(source);
        assert_eq!(flow.written_names, ["JSON"], "{source}");
        assert!(!flow.written, "{source}");
    }
    let both = flow("w.JSON = v; w[k] = v;");
    assert!(both.written && both.written_names == ["JSON"]);
}

#[test]
fn a_write_to_the_scripts_own_new_object_is_reported_by_name_when_it_is_shared() {
    for source in [
        "var s = {}; s[k] = v;",
        "const s = []; s[k] = v;",
        "let s; s = {}; s[k] = v;",
        "function s() {} s[k] = v;",
        "class s {} s[k] = v;",
    ] {
        let flow = flow(source);
        assert_eq!(flow.stores, ["s"], "{source}");
        assert!(!flow.written, "{source}");
    }
    let local = flow("(() => { var s; s = {}; s[k] = v; })();");
    assert!(local.stores.is_empty() && !local.written);
}

#[test]
fn an_unknown_key_read_off_a_possible_window_is_reported() {
    for source in [
        "document.defaultView[k].x();",
        "const { [k]: x } = document.defaultView;",
        "const { defaultView: { ...all } } = document;",
        "({ ...all } = document.defaultView);",
    ] {
        assert!(flow(source).reads_unknown_keys, "{source}");
    }
    for source in [
        "box[k];",
        "document.defaultView.x;",
        "document.defaultView[0];",
    ] {
        assert!(!flow(source).reads_unknown_keys, "{source}");
    }
}

#[test]
fn a_name_in_an_object_given_to_a_definer_counts_as_a_write_by_that_name() {
    let by_name = "f().JSON = v;";
    for source in [
        "Object.assign(f(), { JSON: v });",
        "Object.assign(f(), a, { b: 1, 'JSON': v });",
        "Object.assign(f(), c ? { JSON: v } : a);",
        "Object.defineProperties(f(), { JSON: d });",
        "Object.defineProperties(f(), { ['JSON']: d });",
    ] {
        assert_eq!(verdict(source, None), verdict(by_name, None), "{source}");
        assert_eq!(flow(source).written_names, ["JSON"], "{source}");
    }
}

#[test]
fn a_name_given_to_a_new_object_or_no_built_in_is_no_write_of_a_built_in() {
    for source in [
        "Object.assign({}, { JSON: v });",
        "Object.assign(f(), { json: v });",
        "Object.defineProperties(f(), { size: { value: 1 } });",
    ] {
        assert_eq!(verdict(source, None), Builtins::Intact, "{source}");
        assert!(flow(source).written_names.is_empty(), "{source}");
    }
}
