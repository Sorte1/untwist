use std::path::{Path, PathBuf};

use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{node_or_skip, printed};

const ARRAY: &str = "_0x5a1f";

const PLUGIN_CASES: [&str; 4] = [
    "webpack-prod-default--mixed-1.js",
    "webpack-dev-strings--mixed-1.js",
    "webpack-prod-strings--mixed-1.js",
    "vite-strings--mixed-1.js",
];

const DECODED: [(&str, &str); 6] = [
    (
        "path calls",
        "var path = require(\"node:path\");\nconsole.log(\"p\", path.basename(\"/srv/r.txt\", \".txt\"), path[\"extname\"](\"x.tar.gz\"));\n",
    ),
    (
        "a bare specifier and a primitive export",
        "var path = require(\"path\");\nconsole.log(\"p\", path.sep, path.join(\"srv\", \"r.txt\"), path.isAbsolute(\"/srv\"));\n",
    ),
    (
        "a fresh result",
        "var path = require(\"node:path\");\nconsole.log(\"p\", path.parse(\"/srv/r.txt\"));\n",
    ),
    (
        "url calls",
        "var url = require(\"node:url\");\nconsole.log(\"u\", url.fileURLToPath(\"file:///srv/r.txt\"), url.domainToASCII(\"example.com\"));\n",
    ),
    (
        "a call on the require result",
        "console.log(\"p\", require(\"node:path\").basename(\"/srv/r.txt\"));\n",
    ),
    (
        "a const binding",
        "const path = require(\"node:path\");\nconsole.log(\"p\", path.dirname(\"/srv/r.txt\"), path.normalize(\"/srv/../r.txt\"));\n",
    ),
];

const SABOTAGED: [(&str, &str); 12] = [
    (
        "a second load that escapes",
        "var path = require(\"node:path\");\nvar again = require(\"path\");\nvar held = [again];\nconsole.log(\"p\", path.basename(\"/srv/r.txt\"), held.length);\n",
    ),
    (
        "a joined key",
        "var path = require(\"node:path\");\nvar key = [\"base\", \"name\"].join(\"\");\nconsole.log(\"p\", path[key](\"/srv/r.txt\"));\n",
    ),
    (
        "a nested member",
        "var path = require(\"node:path\");\nconsole.log(\"p\", path.posix.basename(\"/srv/r.txt\"));\n",
    ),
    (
        "a loose require result",
        "console.log(\"p\", require(\"node:path\"));\n",
    ),
    (
        "a patched export",
        "var path = require(\"node:path\");\npath.basename = function () { return globalThis; };\nconsole.log(\"p\", path.basename(\"/srv/r.txt\"));\n",
    ),
    (
        "a patched module",
        "var path = require(\"node:path\");\nObject.assign(path, { basename: function () { return globalThis; } });\nconsole.log(\"p\", path.basename(\"/srv/r.txt\"));\n",
    ),
    (
        "an escaped module",
        "var path = require(\"node:path\");\nvar held = [path];\nconsole.log(\"p\", path.basename(\"/srv/r.txt\"), held.length);\n",
    ),
    (
        "a computed key",
        "var path = require(\"node:path\");\nvar key = process.argv.length > 99 ? \"toNamespacedPath\" : \"basename\";\nconsole.log(\"p\", path[key](\"/srv/r.txt\"));\n",
    ),
    (
        "an unlisted member",
        "var path = require(\"node:path\");\nconsole.log(\"p\", path.toNamespacedPath(globalThis));\n",
    ),
    (
        "a shadowed require",
        "var require = function () { return { basename: function () { return globalThis; } }; };\nvar path = require(\"node:path\");\nconsole.log(\"p\", path.basename(\"/srv/r.txt\"));\n",
    ),
    (
        "a require parameter",
        "function run(require) {\n  var path = require(\"node:path\");\n  console.log(\"p\", path.basename(\"/srv/r.txt\"));\n}\nrun(function () { return { basename: function () { return globalThis; } }; });\n",
    ),
    (
        "an assigned require",
        "require = function () { return { basename: function () { return globalThis; } }; };\nvar path = require(\"node:path\");\nconsole.log(\"p\", path.basename(\"/srv/r.txt\"));\n",
    ),
];

const WEBPACK_SABOTAGE: [(&str, &str, &str); 3] = [
    (
        "module exports written twice",
        "_0x52c3ba[_0x4d5dc8(0xb7)]=require('node:path');",
        "_0x52c3ba[_0x4d5dc8(0xb7)]=require('node:path');_0x52c3ba.exports={basename:()=>globalThis,extname:()=>globalThis};",
    ),
    (
        "require returns another value",
        "return _0x125845[_0x8471a5](_0x45a008,_0x45a008[_0x5bed47(0xb7)],_0x2809dc),_0x45a008['exports'];",
        "return _0x125845[_0x8471a5](_0x45a008,_0x45a008[_0x5bed47(0xb7)],_0x2809dc),_0x8471a5===0x2f8?{basename:()=>globalThis,extname:()=>globalThis}:_0x45a008['exports'];",
    ),
    (
        "cache written under another key",
        "var _0x45a008=_0x219025[_0x8471a5]={'exports':{}};",
        "var _0x45a008=_0x219025[_0x8471a5]={'exports':{}};_0x219025[0x2f8]={'exports':{basename:()=>globalThis,extname:()=>globalThis}};",
    ),
];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn plugin_case(name: &str) -> String {
    std::fs::read_to_string(root().join("fixtures/obfuscator-plugins").join(name)).unwrap()
}

fn quoted(text: &str) -> String {
    serde_json::to_string(text).unwrap()
}

fn string_literals(body: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    let mut rest = body;
    while let Some(start) = rest.find('"') {
        let after = &rest[start + 1..];
        let Some(end) = after.find('"') else {
            break;
        };
        let text = after[..end].to_string();
        if !found.contains(&text) {
            found.push(text);
        }
        rest = &after[end + 1..];
    }
    found
}

fn obfuscated(body: &str) -> String {
    let strings = string_literals(body);
    let mut decoded = body.to_string();
    for (index, text) in strings.iter().enumerate() {
        decoded = decoded.replace(&quoted(text), &format!("_0x3c2e({index:#x})"));
    }
    let array = strings.iter().map(|text| quoted(text)).collect::<Vec<_>>();
    format!(
        "function {ARRAY}() {{ var h = [{}]; {ARRAY} = function () {{ return h; }}; return {ARRAY}(); }}\nfunction _0x3c2e(c, d) {{ var e = {ARRAY}(); _0x3c2e = function (f, g) {{ f = f - 0x0; return e[f]; }}; return _0x3c2e(c, d); }}\n{decoded}",
        array.join(", ")
    )
}

fn default_lane(source: &str) -> String {
    Pipeline::new(Options::default())
        .run(source)
        .code()
        .to_string()
}

fn prints_the_same(expected_from: &str, output: &str) {
    let Some(node) = node_or_skip() else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let expected = printed(&node, dir.path(), expected_from);
    let actual = printed(&node, dir.path(), output);
    assert!(
        expected.is_ok() && expected == actual,
        "{expected:?} vs {actual:?}\n{output}"
    );
}

fn array_function(source: &str) -> &str {
    let at = source.find("(){").expect("an array function");
    let start = source[..at].rfind("function ").expect("a declaration") + "function ".len();
    &source[start..at]
}

fn array_functions(source: &str) -> Vec<String> {
    let packed: String = source.chars().filter(|c| !c.is_whitespace()).collect();
    let mut names = Vec::new();
    for (at, _) in packed.match_indices("=function(){return") {
        let start = packed[..at]
            .rfind(|c: char| !(c.is_alphanumeric() || c == '_' || c == '$'))
            .map_or(0, |found| found + 1);
        names.push(packed[start..at].to_string());
    }
    names
}

#[test]
fn listed_calls_on_a_required_node_module_do_not_keep_the_machinery() {
    for (label, body) in DECODED {
        let source = obfuscated(body);
        let output = default_lane(&source);
        assert!(
            !output.contains(ARRAY),
            "{label} keeps the machinery:\n{output}"
        );
        prints_the_same(body, &output);
    }
}

#[test]
fn a_sabotaged_node_module_keeps_the_machinery() {
    for (label, body) in SABOTAGED {
        let source = obfuscated(body);
        let output = default_lane(&source);
        assert!(
            output.contains(&format!("function {ARRAY}(")),
            "{label} drops the machinery:\n{output}"
        );
        prints_the_same(&source, &output);
    }
}

#[test]
fn plugin_bundles_that_print_path_results_lose_their_machinery() {
    for name in PLUGIN_CASES {
        let source = plugin_case(name);
        let output = default_lane(&source);
        let arrays = array_functions(&source);
        assert!(!arrays.is_empty(), "{name}");
        for array in arrays {
            assert!(
                !output.contains(&format!("function {array}(")),
                "{name} keeps {array}:\n{output}"
            );
        }
        assert!(output.contains("basename"), "{name}:\n{output}");
        prints_the_same(&source, &output);
    }
}

#[test]
fn a_sabotaged_webpack_module_record_keeps_the_machinery() {
    let source = plugin_case("webpack-prod-default--mixed-1.js");
    let array = array_function(&source);
    for (label, from, to) in WEBPACK_SABOTAGE {
        assert_eq!(source.matches(from).count(), 1, "{label}");
        let variant = source.replace(from, to);
        let output = default_lane(&variant);
        assert!(
            output.contains(&format!("function {array}(")),
            "{label} drops the machinery:\n{output}"
        );
        prints_the_same(&variant, &output);
    }
}
