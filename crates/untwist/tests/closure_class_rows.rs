use std::path::{Path, PathBuf};

use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{self, node_or_skip, Mode};

fn fixture(name: &str) -> String {
    let path: PathBuf = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/closure")
        .join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|err| panic!("{}: {err}", path.display()))
}

fn transformed(unsafe_transforms: bool, text: &str) -> String {
    let options = Options {
        unsafe_transforms,
        unpack: false,
        jsx: false,
        ..Options::default()
    };
    Pipeline::new(options).run(text).code().to_string()
}

fn tampered(name: &str, from: &str, to: &str) -> String {
    let text = fixture(name);
    assert!(text.contains(from), "{name} does not hold {from}");
    text.replacen(from, to, 1)
}

const EXTENDS: &str = "simple-es5--class-extends-1.js";
const BUILTINS: &str = "simple-es5--class-builtins-1.js";
const IDENTITY: &str = "simple-es5--class-identity-1.js";
const ANIMAL_FUNCTION: &str = "var Animal = function";
const DOG_CLASS: &str = "var Dog = class extends Animal";

#[test]
fn closure_classes_become_classes_under_unsafe() {
    let code = transformed(true, &fixture(EXTENDS));
    assert!(code.contains("var Animal = class {"), "{code}");
    assert!(code.contains(DOG_CLASS), "{code}");
    assert!(code.contains("var Puppy = class extends Dog {}"), "{code}");
    assert!(code.contains("super(a);"), "{code}");
    assert!(code.contains("super.speak()"), "{code}");
    assert!(code.contains("super.kind"), "{code}");
    assert!(code.contains("get kind()"), "{code}");
    assert!(code.contains("static create(a)"), "{code}");
    assert!(!code.contains("$jscomp"), "{code}");
}

#[test]
fn the_default_lane_keeps_closure_classes() {
    let code = transformed(false, &fixture(EXTENDS));
    assert!(code.contains("$jscomp.inherits(Dog, Animal)"), "{code}");
    assert!(!code.contains(DOG_CLASS), "{code}");
}

#[test]
fn builtin_parents_take_the_default_constructor_and_the_error_copy_becomes_super() {
    let code = transformed(true, &fixture(BUILTINS));
    assert!(
        code.contains("var Stack = class extends Array {\n  peek()"),
        "{code}"
    );
    assert!(
        code.contains("var Registry = class extends Map {"),
        "{code}"
    );
    assert!(
        code.contains("var AppError = class extends Error {"),
        "{code}"
    );
    assert!(code.contains("super(a);"), "{code}");
    assert!(!code.contains("$jscomp"), "{code}");
}

#[test]
fn a_class_called_without_new_stays_a_function() {
    let text = format!(
        "{}\ntry {{ Animal(\"x\"); }} catch (e) {{}}\n",
        fixture(EXTENDS)
    );
    let code = transformed(true, &text);
    assert!(code.contains(ANIMAL_FUNCTION), "{code}");
    assert!(code.contains(DOG_CLASS), "{code}");
}

#[test]
fn a_parent_called_through_call_outside_a_super_call_stays_a_function() {
    let text = format!(
        "{}\nvar o = {{}};\nAnimal.call(o, \"x\");\n",
        fixture(EXTENDS)
    );
    let code = transformed(true, &text);
    assert!(code.contains(ANIMAL_FUNCTION), "{code}");
}

#[test]
fn a_for_in_loop_keeps_every_class() {
    let text = format!("{}\nfor (var k in d) console.log(k);\n", fixture(EXTENDS));
    let code = transformed(true, &text);
    assert!(code.contains(ANIMAL_FUNCTION), "{code}");
    assert!(!code.contains(DOG_CLASS), "{code}");
}

#[test]
fn a_written_prototype_keeps_the_class() {
    let text = format!("{}\nAnimal.prototype = {{}};\n", fixture(EXTENDS));
    let code = transformed(true, &text);
    assert!(code.contains(ANIMAL_FUNCTION), "{code}");
}

#[test]
fn listing_a_prototype_keeps_the_class() {
    let text = format!(
        "{}\nconsole.log(Object.keys(Dog.prototype).join());\n",
        fixture(EXTENDS)
    );
    let code = transformed(true, &text);
    assert!(!code.contains(DOG_CLASS), "{code}");
}

#[test]
fn a_super_class_read_keeps_every_class() {
    let text = format!(
        "{}\nconsole.log(Dog.superClass_ === Animal.prototype);\n",
        fixture(EXTENDS)
    );
    let code = transformed(true, &text);
    assert!(!code.contains(DOG_CLASS), "{code}");
}

#[test]
fn a_method_that_reads_arguments_callee_keeps_its_class() {
    let text = tampered(
        EXTENDS,
        "return this.name+\" makes a sound\"",
        "return arguments.callee&&this.name+\" makes a sound\"",
    );
    let code = transformed(true, &text);
    assert!(code.contains(ANIMAL_FUNCTION), "{code}");
}

#[test]
fn a_this_inside_a_nested_function_keeps_its_class() {
    let text = tampered(
        EXTENDS,
        "this.breed=b",
        "this.breed=function(){return this}()?b:b",
    );
    let code = transformed(true, &text);
    assert!(!code.contains(DOG_CLASS), "{code}");
}

#[test]
fn a_write_to_an_undeclared_name_keeps_its_class() {
    let text = tampered(EXTENDS, "this.breed=b", "leaked=1;this.breed=b");
    let code = transformed(true, &text);
    assert!(!code.contains(DOG_CLASS), "{code}");
}

#[test]
fn a_function_declaration_used_before_its_definition_stays_hoisted() {
    let text = tampered(
        EXTENDS,
        "function Legacy(a)",
        "console.log(typeof Legacy);function Legacy(a)",
    );
    let code = transformed(true, &text);
    assert!(code.contains("function Legacy(a)"), "{code}");
    assert!(code.contains("var Modern = class extends Legacy"), "{code}");
}

#[test]
fn classes_called_without_new_and_listed_keep_their_constructors() {
    let code = transformed(true, &fixture(IDENTITY));
    assert!(code.contains("var Shape = function"), "{code}");
}

const UNLINKED: &str = "Square.prototype = Object.create(Shape.prototype);\nSquare.prototype.constructor = Square;\nObject.setPrototypeOf(Square, Shape);\nSquare.superClass_ = Shape.prototype;";

#[test]
fn a_kept_class_link_becomes_the_statements_inherits_runs() {
    let code = transformed(true, &fixture(IDENTITY));
    assert!(code.contains(UNLINKED), "{code}");
    assert!(!code.contains("$jscomp."), "{code}");
}

fn object_declared() -> String {
    format!("var Object = globalThis.Object;\n{}", fixture(IDENTITY))
}

#[test]
fn a_program_declaring_object_keeps_the_inherits_call() {
    let code = transformed(true, &object_declared());
    assert!(code.contains("$jscomp.inherits(Square, Shape);"), "{code}");
    assert!(!code.contains("Object.setPrototypeOf(Square"), "{code}");
}

#[test]
fn the_default_lane_keeps_a_kept_class_link() {
    let code = transformed(false, &fixture(IDENTITY));
    assert!(code.contains("$jscomp.inherits(Square, Shape);"), "{code}");
}

#[test]
fn kept_class_links_run_like_node() {
    let Some(node) = node_or_skip() else {
        return;
    };
    let programs = vec![
        ("class identity".to_string(), fixture(IDENTITY)),
        ("object declared".to_string(), object_declared()),
        (
            "superClass_ read".to_string(),
            format!(
                "{}\nconsole.log(Square.superClass_ === Shape.prototype);",
                fixture(IDENTITY)
            ),
        ),
    ];
    let run_unsafe = |text: &str| transformed(true, text);
    let modes: [Mode<'_>; 1] = [("unsafe", &run_unsafe)];
    let wrong = node_rows::mismatches(&node, &programs, &modes);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn an_unrecognised_polyfill_keeps_every_class() {
    let text = tampered(
        EXTENDS,
        "function(a){return a?a:{}}",
        "function(a){return {}}",
    );
    let code = transformed(true, &text);
    assert!(code.contains(ANIMAL_FUNCTION), "{code}");
    assert!(!code.contains(DOG_CLASS), "{code}");
}

fn refused_chain(length: usize) -> String {
    let prelude = fixture(EXTENDS);
    let runtime = &prelude[..prelude.find("var Animal=function").expect("runtime end")];
    let mut text = format!("{runtime}\nfunction K0(a){{this.v=a}}\n");
    for i in 1..=length {
        let parent = i - 1;
        text.push_str(&format!(
            "var K{i}=function(a){{K{parent}.call(this,a)}};$jscomp.inherits(K{i},K{parent});K{i}.prototype.m{i}=function(){{return {i}}};\n"
        ));
    }
    text.push_str(&format!("try{{K{length}(1)}}catch(e){{}}\n"));
    text
}

#[test]
fn a_long_refused_class_chain_is_settled_quickly() {
    let text = refused_chain(3000);
    let started = std::time::Instant::now();
    let code = transformed(true, &text);
    let elapsed = started.elapsed();
    assert!(code.contains("var K3000 = function"), "K3000 converted");
    assert!(code.contains("var K1 = function"), "K1 converted");
    assert!(elapsed.as_secs() < 8, "{elapsed:?}");
}
