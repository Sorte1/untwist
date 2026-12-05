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
    assert!(stale.exists());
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

const BANNERED: &str = "// @scope/pkg 1.2.3: a.js | b.js, same code in other 9.9.9
function a() { return 1; }
// react 18.2.0: b.js
function b() { return 2; }
// evil 1.0.0: ../../../../etc/passwd
function c() { return 3; }
var long = 1;
console.log(a() + b() + c());
";

#[test]
fn a_banner_shaped_input_comment_labels_no_library() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let view = dir.path().join("view");
    stdout_of(BANNERED, &["--view-split", view.to_str().expect("a path")]);
    let index = index(&view);
    assert!(!units(&index).is_empty());
    assert!(
        units(&index).iter().all(|unit| unit["origin"] != "library"),
        "{index}"
    );
}

#[test]
fn force_keeps_a_directory_untwist_did_not_write() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let view = dir.path().join("proj");
    let keep = view.join("units").join("deep").join("keep.txt");
    fs::create_dir_all(keep.parent().expect("a parent")).expect("a user directory");
    fs::write(&keep, "user data").expect("a user file");
    fs::write(view.join("readme.txt"), "notes").expect("a user file");
    let refused = stdin_output(
        TABLE,
        &["--view-split", view.to_str().expect("a path"), "-f"],
    );
    assert_eq!(refused.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&refused.stderr).contains("holds no view split"));
    assert!(keep.exists());
    assert!(view.join("readme.txt").exists());
}

#[test]
fn force_removes_only_the_units_its_index_lists() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let view = dir.path().join("view");
    let path = view.to_str().expect("a path");
    stdout_of(TABLE, &["--view-split", path]);
    let mine = view.join("units").join("mine.txt");
    fs::write(&mine, "user data").expect("a user file");
    stdout_of(STATEMENTS, &["--view-split", path, "--force"]);
    assert!(mine.exists());
    let index = index(&view);
    assert_eq!(index["shape"], "statements");
    let listed: Vec<String> = units(&index)
        .iter()
        .map(|unit| unit["file"].as_str().expect("file").to_string())
        .collect();
    let mut on_disk: Vec<String> = fs::read_dir(view.join("units"))
        .expect("units")
        .map(|entry| {
            format!(
                "units/{}",
                entry.expect("an entry").file_name().to_string_lossy()
            )
        })
        .filter(|name| name.ends_with(".js"))
        .collect();
    on_disk.sort();
    assert_eq!(on_disk, listed);
}

#[test]
fn an_output_inside_the_view_directory_is_refused() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let view = dir.path().join("vc");
    fs::create_dir_all(&view).expect("a directory");
    let out = view.join("units");
    let run = stdin_output(
        STATEMENTS,
        &[
            "-o",
            out.to_str().expect("a path"),
            "-f",
            "--view-split",
            view.to_str().expect("a path"),
        ],
    );
    assert_eq!(run.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&run.stderr).contains("refusing to write the view split"));
    assert!(out.join("deobfuscated.js").exists());
}

#[cfg(unix)]
#[test]
fn a_dangling_link_in_the_view_directory_is_not_written_through() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let view = dir.path().join("pg");
    let elsewhere = dir.path().join("tgt");
    fs::create_dir_all(&view).expect("a directory");
    fs::create_dir_all(&elsewhere).expect("a directory");
    let target = elsewhere.join("created-elsewhere.md");
    std::os::unix::fs::symlink(&target, view.join("index.md")).expect("a link");
    let path = view.to_str().expect("a path");
    let run = stdin_output(TABLE, &["--view-split", path, "-f"]);
    assert_eq!(run.status.code(), Some(1));
    assert!(!target.exists());
    fs::remove_file(view.join("index.md")).expect("the link goes");
    stdout_of(TABLE, &["--view-split", path]);
    std::os::unix::fs::symlink(&target, view.join("index.md.tmp")).expect("a link");
    fs::remove_file(view.join("index.md")).expect("the index goes");
    fs::rename(view.join("index.md.tmp"), view.join("index.md")).expect("a link in its place");
    stdout_of(TABLE, &["--view-split", path, "-f"]);
    assert!(!target.exists());
    assert!(!fs::symlink_metadata(view.join("index.md"))
        .expect("an index")
        .file_type()
        .is_symlink());
}
