mod common;

use std::fs;
use std::path::Path;

use common::stdin_output;

const TABLE: &str = "(function (modules) {
  var cache = {};
  function load(id) {
    if (cache[id]) return cache[id].exports;
    var module = cache[id] = { exports: {} };
    modules[id].call(module.exports, module, module.exports, load);
    return module.exports;
  }
  return load(2);
})([
  function (module, exports) {
    exports.base = 40;
  },
  function (module, exports, load) {
    exports.answer = load(0).base + 2;
  },
  function (module, exports, load) {
    console.log(load(1).answer);
  }
]);
";

const STATEMENTS: &str = "(function () {
  \"use strict\";
  var first = 1;
  function second() {
    return first + 1;
  }
  class Third {
    get value() {
      return second();
    }
  }
  console.log(new Third().value);
})();
";

fn stdout_of(source: &str, args: &[&str]) -> String {
    let out = stdin_output(source, args);
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).expect("utf-8 stdout")
}

fn index(dir: &Path) -> serde_json::Value {
    let text = fs::read_to_string(dir.join("index.json")).expect("index.json");
    serde_json::from_str(&text).expect("index.json is JSON")
}

fn units(index: &serde_json::Value) -> &Vec<serde_json::Value> {
    index["units"].as_array().expect("units")
}

fn field(unit: &serde_json::Value, name: &str) -> usize {
    unit[name].as_u64().expect(name) as usize
}

fn assert_tiles(dir: &Path, index: &serde_json::Value, code: &str) {
    let mut at = 0;
    let mut line = 1;
    for unit in units(index) {
        assert_eq!(field(unit, "start_byte"), at, "{unit}");
        assert_eq!(field(unit, "start_line"), line, "{unit}");
        let end = field(unit, "end_byte");
        let body = &code[at..end];
        let file = fs::read_to_string(dir.join(unit["file"].as_str().expect("file")))
            .expect("a unit file");
        let (banner, rest) = file.split_once('\n').expect("a banner line");
        assert!(banner.starts_with("// untwist view-split "), "{banner}");
        assert!(banner.ends_with("| view only, does not run"), "{banner}");
        assert_eq!(rest.trim_end_matches('\n'), body.trim_end_matches('\n'));
        line = field(unit, "end_line") + 1;
        at = end;
    }
    assert_eq!(at, code.len());
    assert_eq!(field(index, "bytes"), code.len());
}

#[test]
fn the_view_of_a_module_table_tiles_the_unchanged_output() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let view = dir.path().join("view");
    let plain = stdout_of(TABLE, &[]);
    let viewed = stdout_of(TABLE, &["--view-split", view.to_str().expect("a path")]);
    assert_eq!(plain, viewed);
    let index = index(&view);
    assert_eq!(index["shape"], "module-table");
    assert_eq!(index["output"], "stdout");
    let kinds: Vec<&str> = units(&index)
        .iter()
        .map(|unit| unit["kind"].as_str().expect("kind"))
        .collect();
    assert_eq!(kinds, ["runtime", "module", "module", "module", "runtime"]);
    let ids: Vec<&str> = units(&index)
        .iter()
        .filter_map(|unit| unit["id"].as_str())
        .collect();
    assert_eq!(ids, ["0", "1", "2"]);
    assert_tiles(&view, &index, plain.strip_suffix('\n').expect("a newline"));
    let markdown = fs::read_to_string(view.join("index.md")).expect("index.md");
    assert!(markdown.contains("do not run on their own"), "{markdown}");
    assert!(
        markdown.contains("[units/002-module-0.js](units/002-module-0.js)"),
        "{markdown}"
    );
}

#[test]
fn the_view_of_a_written_file_points_at_it() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let out = dir.path().join("out");
    let view = dir.path().join("view");
    let args = [
        "-o",
        out.to_str().expect("a path"),
        "--view-split",
        view.to_str().expect("a path"),
    ];
    stdout_of(STATEMENTS, &args);
    let written = fs::read_to_string(out.join("deobfuscated.js")).expect("the output");
    let index = index(&view);
    assert_eq!(index["shape"], "statements");
    assert!(index["output"]
        .as_str()
        .expect("output")
        .ends_with("deobfuscated.js"));
    assert_tiles(&view, &index, &written);
    assert!(units(&index).iter().all(|unit| unit["origin"] != "library"));
}

#[test]
fn a_used_view_directory_needs_force() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let view = dir.path().join("view");
    let path = view.to_str().expect("a path");
    stdout_of(TABLE, &["--view-split", path]);
    let stale = view.join("units").join("999-stale.js");
    fs::write(&stale, "stale").expect("a stale unit");
    let refused = stdin_output(TABLE, &["--view-split", path]);
    assert_eq!(refused.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&refused.stderr).contains("is not empty (use --force)"));
    stdout_of(TABLE, &["--view-split", path, "--force"]);
    assert!(!stale.exists());
    assert_eq!(units(&index(&view)).len(), 5);
}

#[test]
fn an_unpacked_bundle_gets_no_view() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let out = dir.path().join("out");
    let view = dir.path().join("view");
    let run = stdin_output(
        common::WEBPACK_4,
        &[
            "--unsafe",
            "-o",
            out.to_str().expect("a path"),
            "--view-split",
            view.to_str().expect("a path"),
        ],
    );
    assert!(run.status.success());
    assert!(String::from_utf8_lossy(&run.stderr)
        .contains("no view split: the output is already split into module files"));
    assert!(!view.exists());
}

#[test]
fn the_json_report_carries_the_view() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let view = dir.path().join("view");
    let report = stdout_of(
        TABLE,
        &[
            "--report",
            "json",
            "--view-split",
            view.to_str().expect("a path"),
        ],
    );
    let report: serde_json::Value = serde_json::from_str(&report).expect("a JSON report");
    assert_eq!(report["view_split"], index(&view));
}
