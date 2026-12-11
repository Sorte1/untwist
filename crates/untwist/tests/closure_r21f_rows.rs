use std::path::{Path, PathBuf};

use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{self, node_or_skip, Mode};

const JUMP_TO_END: &str = "z.prototype.jumpToEnd=z.prototype.U;";
const YIELD: &str =
    "z.prototype.yield=function(a,b){this.i=b;return{value:a}};z.prototype.yield=z.prototype.yield;";
const YIELD_ALL_USER: &str = "function X1(){return H(X1,function(b){if(b.i==1)return b.O([1,2],2);return b.o(0)})}console.log(\"X1\",JSON.stringify([].concat(l(X1()))));";
const SITE: &str = "var p=typeof Symbol!=\"undefined\"&&Symbol.iterator&&x[Symbol.iterator];if(p)r=p.call(x);else if(typeof x.length==\"number\")r={next:function(){return{done:!0}}};else throw Error(String(x)+\" is not an iterable or ArrayLike\");var u=r,a=u.next().value,b=u.next().value;";

fn fixture(name: &str) -> String {
    let path: PathBuf = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/closure")
        .join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|err| panic!("{}: {err}", path.display()))
}

fn cut(name: &str, before: &str) -> String {
    let text = fixture(name);
    let end = text
        .find(before)
        .unwrap_or_else(|| panic!("{name} lacks {before}"));
    text[..end].to_string()
}

fn runtime() -> String {
    cut("advanced-es5--generators-1.js", "function K(a,b,c)")
}

fn fixed_runtime() -> String {
    cut(
        "advanced-es5--spread-1.js",
        "function O(){for(var a=Number(this)",
    )
}

fn replaced(text: &str, from: &str, to: &str) -> String {
    assert!(text.contains(from), "the runtime does not hold {from}");
    text.replacen(from, to, 1)
}

fn options(unsafe_transforms: bool) -> Options {
    Options {
        unsafe_transforms,
        unpack: false,
        jsx: false,
        ..Options::default()
    }
}

fn transformed(unsafe_transforms: bool, text: &str) -> String {
    Pipeline::new(options(unsafe_transforms))
        .run(text)
        .code()
        .to_string()
}

fn yield_aliased(to: &str) -> String {
    let rt = replaced(
        &runtime(),
        JUMP_TO_END,
        &format!("{JUMP_TO_END}z.prototype.yield={to};"),
    );
    format!("{rt}\n{YIELD_ALL_USER}")
}

fn yield_gone() -> String {
    let rt = replaced(&runtime(), YIELD, "");
    format!("{rt}try{{\n{YIELD_ALL_USER}}}catch(e){{console.log(e.message)}}")
}

fn constructor_named() -> String {
    let rt = runtime()
        .replace("J:", "constructor:")
        .replace(".J", ".constructor");
    format!("{rt}\nfunction L(){{var a;return H(L,function(b){{return b.i==1?b.yield(\"first\",2):b.i!=3?(a=b.A,b.yield(\"got \"+a,3)):b.return(\"inner-done\")}})}}var N=L();try{{console.log(JSON.stringify([N.next(),N.next(\"x\"),N.next(),N.next()]))}}catch(e){{console.log(\"threw\",String(e))}}")
}

fn probe_vars_read() -> String {
    format!("{}\nfunction N(){{return M(function(a){{return a.i==1?a.yield(\"x\",2):a.yield(\"y\",0)}})}}console.log([].concat(q(N()),q(N())).join(\"\"));\nconsole.log(z, JSON.stringify(A), JSON.stringify(B));", fixed_runtime())
}

fn reassigned_source() -> String {
    format!("var o2=[8,9];function f(x){{var r; var q={{get [Symbol.iterator](){{x=o2;return function(){{return [1,2][Symbol.iterator].call(this)}}}}}};x=q;{SITE} return [a,b]}}\nconsole.log(JSON.stringify(f([1,2,3])));")
}

fn programs() -> Vec<(String, String)> {
    vec![
        (
            "yield aliased to jumpToEnd".to_string(),
            yield_aliased("z.prototype.U"),
        ),
        ("yield missing".to_string(), yield_gone()),
        ("a field named constructor".to_string(), constructor_named()),
        ("probe vars read".to_string(), probe_vars_read()),
        (
            "source reassigned by a getter".to_string(),
            reassigned_source(),
        ),
    ]
}

#[test]
fn a_yield_all_whose_yield_is_not_the_runtime_keeps_the_runtime() {
    for text in [
        yield_aliased("z.prototype.U"),
        yield_gone(),
        yield_aliased("z.prototype.valueOf"),
    ] {
        let code = transformed(true, &text);
        assert!(!code.contains("yield* [1, 2]"), "{code}");
    }
}

#[test]
fn a_placeholder_named_like_an_object_member_keeps_the_runtime() {
    let code = transformed(true, &constructor_named());
    assert!(!code.contains("function* L()"), "{code}");
}

#[test]
fn a_probe_whose_vars_are_read_elsewhere_stays() {
    let code = transformed(true, &probe_vars_read());
    assert!(code.contains("Object.setPrototypeOf"), "{code}");
}

#[test]
fn a_source_written_by_another_function_keeps_the_inlined_make_iterator() {
    let code = transformed(true, &reassigned_source());
    assert!(code.contains("is not an iterable or ArrayLike"), "{code}");
}

#[test]
fn the_r21f_closure_repros_run_like_node() {
    let Some(node) = node_or_skip() else {
        return;
    };
    let run_unsafe = |text: &str| transformed(true, text);
    let run_default = |text: &str| transformed(false, text);
    let modes: [Mode<'_>; 2] = [("unsafe", &run_unsafe), ("default", &run_default)];
    let wrong = node_rows::mismatches(&node, &programs(), &modes);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

const MULTI_USER: &str = "function Y1(){return H(Y1,function(b){if(b.i==1)return b.yield(\"a\",2);if(b.i==2)return b.o(3);return b.yield(\"c\",0)})}";

fn multi(second: &str) -> Vec<String> {
    vec![format!("{}\n{MULTI_USER}", runtime()), second.to_string()]
}

fn multi_lane(inputs: &[String], unsafe_transforms: bool) -> String {
    let sources: Vec<&str> = inputs.iter().map(String::as_str).collect();
    Pipeline::new(options(unsafe_transforms))
        .run_many(&sources)
        .codes
        .join("\n")
}

fn multis() -> Vec<(String, Vec<String>)> {
    vec![
        (
            "another input writes the context".to_string(),
            multi("z.prototype.o=function(a){console.log(\"evil\");this.i=a};console.log(\"Y1\",JSON.stringify([].concat(l(Y1()))));"),
        ),
        (
            "another input reads the runtime".to_string(),
            multi("console.log(typeof H, typeof z, typeof E, typeof x);console.log(\"Y1\",JSON.stringify([].concat(l(Y1()))));"),
        ),
    ]
}

#[test]
fn another_input_naming_the_renamed_runtime_keeps_it() {
    for (label, inputs) in multis() {
        let code = multi_lane(&inputs, true);
        assert!(!code.contains("function* Y1()"), "{label}: {code}");
        assert!(code.contains("function H("), "{label}: {code}");
    }
}

#[test]
fn inputs_naming_the_renamed_runtime_run_like_node() {
    let Some(node) = node_or_skip() else {
        return;
    };
    for (label, inputs) in multis() {
        let joined = inputs.join("\n");
        let run_unsafe = |_: &str| multi_lane(&inputs, true);
        let run_default = |_: &str| multi_lane(&inputs, false);
        let modes: [Mode<'_>; 2] = [("unsafe", &run_unsafe), ("default", &run_default)];
        let wrong = node_rows::mismatches(&node, &[(label, joined)], &modes);
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }
}

const ALIASES: usize = 32_000;

fn alias_statements() -> String {
    (0..ALIASES)
        .map(|i| format!("z.prototype.q{i}=z.prototype.o;"))
        .collect()
}

fn aliases_on_the_runtime() -> String {
    let rt = replaced(
        &runtime(),
        JUMP_TO_END,
        &format!("{JUMP_TO_END}{}", alias_statements()),
    );
    format!("{rt}\nfunction G1(){{return H(G1,function(b){{return b.yield(1,0)}})}}console.log([].concat(l(G1())).join(\",\"));")
}

fn aliases_without_the_runtime() -> String {
    format!(
        "function z(){{}}z.prototype.o=function(){{}};{}console.log(typeof z);",
        alias_statements()
    )
}

fn fastest(text: &str) -> f64 {
    (0..2)
        .map(|_| {
            let started = std::time::Instant::now();
            transformed(false, text);
            started.elapsed().as_secs_f64()
        })
        .fold(f64::INFINITY, f64::min)
}

#[test]
fn many_prototype_aliases_cost_like_the_same_statements_without_the_runtime() {
    let control = fastest(&aliases_without_the_runtime());
    let measured = fastest(&aliases_on_the_runtime());
    assert!(
        measured < control * 6.0,
        "{measured:.2}s against {control:.2}s"
    );
}
