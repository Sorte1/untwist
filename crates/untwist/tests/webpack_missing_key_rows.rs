use std::path::Path;

use untwist::{Options, Pipeline};
use untwist_testing::node::run;
use untwist_testing::node_rows::node_or_skip;

const RUNTIME: &str = r#""use strict";
(()=>{var r={1:(e,t,r)=>{"use strict";r.r(t);var a=r(2);ENTRY},2:(e,t,r)=>{"use strict";r.r(t),r.d(t,{le:()=>le,mul:()=>mul});function mul(g,h){return g*h}function le(g,h){return g<=h}}},n={};function o(e){var t=n[e];if(void 0!==t)return t.exports;var a=n[e]={exports:{}};return r[e](a,a.exports,o),a.exports}o.d=(e,t)=>{for(var r in t)o.o(t,r)&&!o.o(e,r)&&Object.defineProperty(e,r,{enumerable:!0,get:t[r]})},o.o=(e,t)=>Object.prototype.hasOwnProperty.call(e,t),o.r=e=>{"undefined"!=typeof Symbol&&Symbol.toStringTag&&Object.defineProperty(e,Symbol.toStringTag,{value:"Module"}),Object.defineProperty(e,"__esModule",{value:!0})};var a=o(o.s=1)})();"#;

const ENTRIES: [(&str, &str); 7] = [
    ("value", "Object.prototype.nope=7;console.log(a.nope,(0,a.mul)(3,4));"),
    ("number", "Object.prototype[5]=7;console.log(a[5],(0,a.mul)(3,4));"),
    ("quoted", "Object.prototype['no pe']=7;console.log(a['no pe'],(0,a.mul)(3,4));"),
    ("called", "Object.prototype.nope=function(){return 7};console.log((0,a.nope)(),(0,a.mul)(3,4));"),
    ("getter", "Object.defineProperty(Object.prototype,'own',{configurable:true,get:function(){return this}});console.log(typeof a.own,(0,a.mul)(3,4));"),
    ("hidden-route", "var k=['__pro','to__'].join('');({})[k].nope=7;console.log(a.nope,(0,a.mul)(3,4));"),
    ("direct", "Object.prototype.nope=7;console.log(r(2).nope,(0,a.mul)(3,4));"),
];

fn bundle(entry: &str) -> String {
    RUNTIME.replace("ENTRY", entry)
}

fn printed(node: &Path, path: &Path) -> String {
    let observed = run(node, path).expect("spawn").expect("terminates");
    format!("{}{}", observed.stdout, observed.stderr)
}

fn unpacked_into(dir: &Path, source: &str, unsafe_transforms: bool) {
    let options = Options {
        unsafe_transforms,
        ..Options::default()
    };
    let out = Pipeline::new(options).run(source);
    out.write_to(dir).expect("write");
    assert!(dir.join("bundle.json").exists(), "{source}");
}

fn module_text(dir: &Path, name: &str) -> String {
    std::fs::read_to_string(dir.join(name)).expect("module")
}

fn assert_unpacked_prints_the_same(node: &Path, label: &str, source: &str) -> String {
    let before = tempfile::tempdir().expect("temp dir");
    let input = before.path().join("input.js");
    std::fs::write(&input, source).expect("write");
    let expected = printed(node, &input);
    for unsafe_transforms in [false, true] {
        let after = tempfile::tempdir().expect("temp dir");
        unpacked_into(after.path(), source, unsafe_transforms);
        let actual = printed(node, &after.path().join("index.js"));
        assert_eq!(actual, expected, "{label} unsafe={unsafe_transforms}");
    }
    expected
}

#[test]
fn a_key_the_program_puts_on_every_object_is_still_read_from_a_module() {
    let Some(node) = node_or_skip() else {
        return;
    };
    for (label, entry) in ENTRIES {
        let expected = assert_unpacked_prints_the_same(&node, label, &bundle(entry));
        assert!(expected.ends_with(" 12\n"), "{label}: {expected}");
    }
}

const PROTOTYPE_DEFINES: [(&str, &str); 6] = [
    ("identifier", "{__proto__:()=>px,mul:()=>mul}"),
    ("string", "{\"__proto__\":()=>px,mul:()=>mul}"),
    ("computed", "{[\"__proto__\"]:()=>px,mul:()=>mul}"),
    ("shorthand", "{__proto__,mul:()=>mul}"),
    ("method", "{__proto__(){return px},mul:()=>mul}"),
    ("getter", "{get __proto__(){return ()=>px},mul:()=>mul}"),
];

fn defining(define: &str) -> String {
    bundle("console.log(a.__proto__===Object.prototype,typeof a.__proto__,(0,a.mul)(3,4));")
        .replace(
            "r.d(t,{le:()=>le,mul:()=>mul});",
            &format!("r.d(t,{define});var px='PX';function __proto__(){{return px}}"),
        )
}

#[test]
fn a_prototype_key_in_the_definitions_is_no_export() {
    let Some(node) = node_or_skip() else {
        return;
    };
    for (label, define) in PROTOTYPE_DEFINES {
        assert_unpacked_prints_the_same(&node, label, &defining(define));
    }
}

#[test]
fn a_module_whose_read_keys_are_all_exported_still_becomes_an_es_module() {
    for unsafe_transforms in [false, true] {
        let dir = tempfile::tempdir().expect("temp dir");
        let source = bundle("console.log((0,a.mul)(3,4),(0,a.le)(1,2));");
        unpacked_into(dir.path(), &source, unsafe_transforms);
        let text = module_text(dir.path(), "mul.js");
        assert!(
            text.contains("export {"),
            "unsafe={unsafe_transforms}: {text}"
        );
    }
}
