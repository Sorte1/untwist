use untwist::{Options, Pipeline, RenameMode};

fn run(source: &str, unsafe_transforms: bool, rename: RenameMode) -> String {
    Pipeline::new(Options {
        unsafe_transforms,
        rename,
        ..Options::default()
    })
    .run(source)
    .code()
    .to_string()
}

fn assert_fixed_point(source: &str) {
    for unsafe_transforms in [false, true] {
        for rename in [RenameMode::None, RenameMode::Mangle] {
            let once = run(source, unsafe_transforms, rename);
            let twice = run(&once, unsafe_transforms, rename);
            assert_eq!(
                once, twice,
                "unsafe {unsafe_transforms} rename {rename:?}\n{source}"
            );
        }
    }
}

const TYPEOF_FIRST: &str = "function _typeof(o) { \"@babel/helpers - typeof\"; return _typeof = \"function\" == typeof Symbol && \"symbol\" == typeof Symbol.iterator ? function (o) { return typeof o; } : function (o) { return o && \"function\" == typeof Symbol && o.constructor === Symbol && o !== Symbol.prototype ? \"symbol\" : typeof o; }, _typeof(o); }\nconsole.log(_typeof(1));\n";

#[test]
fn a_library_helper_at_the_start_of_the_file_is_labelled_above_its_declaration() {
    let once = run(TYPEOF_FIRST, false, RenameMode::None);
    assert!(
        once.starts_with("// @babel/runtime"),
        "the banner sits above the helper:\n{once}"
    );
    assert_fixed_point(TYPEOF_FIRST);
}

#[test]
fn a_test_that_folds_to_a_constant_late_is_folded_in_the_same_run() {
    assert_fixed_point("function w(a, b) { return a - b; }\nw(2, 2) || console.log(\"zero\");\n");
    assert_fixed_point(
        "function w(a, b) { return a - b; }\nvar k = 1;\nif (!(w(2, 2) && k)) { console.log(\"A\"); } else { console.log(\"B\"); }\n",
    );
    assert_fixed_point(
        "function f() {\n  var o = { a: 0, b: \"x\" };\n  o.a || console.log(\"zero\", o.b);\n}\nf();\n",
    );
}

#[test]
fn a_var_named_let_is_declared_const_once_it_is_renamed() {
    let source =
        "function named() {\n  var let = 1;\n  return let + 1;\n}\nconsole.log(named());\n";
    let once = run(source, false, RenameMode::Mangle);
    assert!(!once.contains("var "), "{once}");
    assert_fixed_point(source);
}

#[test]
fn an_else_block_left_with_a_lone_if_after_a_var_is_hoisted_becomes_else_if() {
    let source = "var o = { read: function (hf) { if (hf) { hf = hf[0]; (hh = document.getElementById(\"m\" + hf.id)) && (hh.style.border = \"\"); } else { var hh; (hh = document.getElementById(\"m\" + hf.id)) && (hh.children[2].innerHTML = \"Failed\"); } } };\nconsole.log(o);\n";
    let once = run(source, false, RenameMode::None);
    assert!(once.contains("} else if (hh = "), "{once}");
    assert_fixed_point(source);
}
