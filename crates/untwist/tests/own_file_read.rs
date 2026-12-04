use untwist::{Options, Pipeline, OWN_FILE_READ};

const SELF_HASH: &str = r#"var _req = require;
function seal() {
  var text = _req("node:fs").readFileSync(__filename);
  var digest = _req("node:crypto").createHash("sha256").update(text).digest("hex");
  if (digest !== "0000000000000000000000000000000000000000000000000000000000000000") {
    throw new Error("integrity check failed");
  }
}
var greeting = "hel" + "lo";
if (!0) console.log(greeting);
"#;

const NO_SELF_READ: &str = r#"var path = require("node:path");
var greeting = "hel" + "lo";
if (!0) console.log(greeting, path.basename(__filename));
"#;

fn lanes(source: &str) -> Vec<(String, bool)> {
    [false, true]
        .into_iter()
        .map(|unsafe_transforms| {
            let output = Pipeline::new(Options {
                unsafe_transforms,
                commonjs_goal: true,
                ..Options::default()
            })
            .run(source);
            let refused = output
                .notes
                .iter()
                .any(|note| note.message == OWN_FILE_READ);
            (output.code().to_string(), refused)
        })
        .collect()
}

#[test]
fn an_input_that_hashes_its_own_file_is_passed_through_in_both_lanes() {
    for (code, refused) in lanes(SELF_HASH) {
        assert!(refused, "no own-file note");
        assert_eq!(code, SELF_HASH);
    }
}

#[test]
fn an_input_that_only_names_its_own_file_is_still_processed() {
    for (code, refused) in lanes(NO_SELF_READ) {
        assert!(!refused);
        assert!(code.contains("\"hello\""), "{code}");
    }
}

const PAD: &str =
    "var _0x1a = [\"a\", \"b\"]; function pad(x) { if (x) { return 1; } else { return 2; } }\n";

const NO_FILE_READS: [&str; 4] = [
    "(function (root, factory) { if (typeof exports === \"object\" && typeof require === \"function\") { module.exports = factory(); } else { root.Lib = factory(); } })(this, function () { var env = typeof process !== \"undefined\" ? process : {}; var m = /a(b)/.exec(\"xab\"); return { env: env, m: m }; });",
    "var isNode = typeof process === \"object\" && process; var req = typeof require === \"function\" ? require : null; console.log(/x/.exec(\"x\"), isNode && 1, req && 1);",
    "var proc = typeof process !== \"undefined\" ? process : undefined; var isNode = proc && proc.versions && proc.versions.node; if (isNode) { var cp = require(\"child_process\"); } console.log(/a/.exec(\"a\")[0], !!isNode);",
    "console.log(/(\\w+)\\.js/.exec(\"app.js\")[1]);",
];

const DECODED_NODE_SCRIPT: &str = r#"var _0x1a = ["log", "env", "HOME", "ls"];
function _0xd(i) { return _0x1a[i]; }
var cp = require("child_process");
console[_0xd(0)](typeof process[_0xd(1)][_0xd(2)]);
cp.exec(_0xd(3), function (e, out) { console[_0xd(0)](out.length > 0); });
"#;

#[test]
fn an_input_that_calls_reads_only_on_values_that_are_no_module_is_processed() {
    for body in NO_FILE_READS {
        let source = format!("{PAD}{body}");
        for (code, refused) in lanes(&source) {
            assert!(!refused, "{body}");
            assert!(!code.contains("function pad(x) { if"), "{code}");
        }
    }
}

#[test]
fn a_node_script_whose_process_key_is_decoded_is_processed() {
    for (code, refused) in lanes(DECODED_NODE_SCRIPT) {
        assert!(!refused, "{code}");
        assert!(code.contains("process.env.HOME"), "{code}");
    }
}

#[test]
fn a_node_script_whose_process_key_stays_unknown_is_passed_through() {
    let source = "var cp = require(\"child_process\");\nvar k = Date.now() > 0 ? \"argv\" : \"env\";\ncp.execSync(\"wc -c \" + process[k][1], { stdio: \"inherit\" });\n";
    for (code, refused) in lanes(source) {
        assert!(refused, "{code}");
        assert_eq!(code, source);
    }
}

const SPELLED_READS: [&str; 8] = [
    "var fs = require(\"fs\"); var d = fs.readFileSync(\"./w01.cjs\", \"utf8\"); console.log(d.length);",
    "var fs = require(\"fs\"); var d; d = fs.readFileSync(\"./w05.cjs\", \"utf8\"); console.log(d.length);",
    "var fs = require(\"fs\"); var s = fs.createReadStream(\"./r10.cjs\"); var n = 0; s.on(\"data\", (c) => { n += c.length; }); s.on(\"end\", () => console.log(n));",
    "var fs = require(\"fs\"); var read = fs.readFileSync.bind(fs); console.log(read(\"./r01.cjs\", \"utf8\").length);",
    "var rf = require(\"util\").promisify(require(\"fs\").readFile); rf(\"./r02.cjs\", \"utf8\").then(function (d) { console.log(d.length); });",
    "var fs = require(\"fs\"); var read; read = fs.readFileSync; console.log(read(\"./r04.cjs\", \"utf8\").length);",
    "var fs = require(\"fs\"); var read = fs.readFileSync, r2 = read; console.log(r2(\"./r08.cjs\", \"utf8\").length);",
    "var cp = require(\"child_process\"); var run = cp.execSync; console.log(run(\"wc -c < r13.cjs\").toString().trim());",
];

#[test]
fn an_input_that_reads_a_spelled_script_path_by_any_route_is_passed_through() {
    for body in SPELLED_READS {
        let source = format!("{PAD}{body}");
        for (code, refused) in lanes(&source) {
            assert!(refused, "{body}");
            assert_eq!(code, source);
        }
    }
}
