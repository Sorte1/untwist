use untwist::{Options, Pipeline, PANICKED, UNPACK_PANICKED};
use untwist_core::pass::rounds::{answered_rounds_for_tests, audit_rounds_for_tests};
use untwist_testing::js_files_in;

const MATRIX_STRIDE: usize = 9;
const UNTRUSTED_SCRIPT_HELPERS: &str = "function _arrayLikeToArray(r, a) { (null == a || a > r.length) && (a = r.length); for (var e = 0, n = Array(a); e < a; e++) n[e] = r[e]; return n; }
function _arrayWithoutHoles(r) { if (Array.isArray(r)) return _arrayLikeToArray(r); }
function _iterableToArray(r) { if (\"undefined\" != typeof Symbol && null != r[Symbol.iterator] || null != r[\"@@iterator\"]) return Array.from(r); }
function _nonIterableSpread() { throw new TypeError(\"Invalid attempt to spread non-iterable instance.\\nIn order to be iterable, non-array objects must have a [Symbol.iterator]() method.\"); }
function _unsupportedIterableToArray(r, a) { if (r) { if (\"string\" == typeof r) return _arrayLikeToArray(r, a); var t = {}.toString.call(r).slice(8, -1); return \"Object\" === t && r.constructor && (t = r.constructor.name), \"Map\" === t || \"Set\" === t ? Array.from(r) : \"Arguments\" === t || /^(?:Ui|I)nt(?:8|16|32)(?:Clamped)?Array$/.test(t) ? _arrayLikeToArray(r, a) : void 0; } }
function _toConsumableArray(r) { return _arrayWithoutHoles(r) || _iterableToArray(r) || _unsupportedIterableToArray(r) || _nonIterableSpread(); }
window[key] = 0;
console.log(_toConsumableArray([1, 2]));
";
const OBFUSCATOR_STRIDE: usize = 23;

fn audited_inputs() -> Vec<(String, String)> {
    let mut inputs = Vec::new();
    for dir in [
        "babel", "esbuild", "hand", "params", "samples", "swc", "terser", "ts",
    ] {
        inputs.extend(js_files_in(&format!("fixtures/untranspile/{dir}")));
    }
    inputs.extend(
        js_files_in("fixtures/untranspile/matrix")
            .into_iter()
            .step_by(MATRIX_STRIDE),
    );
    inputs.extend(js_files_in("fixtures/unminify"));
    inputs.push((
        "untrusted script helpers".to_string(),
        UNTRUSTED_SCRIPT_HELPERS.to_string(),
    ));
    inputs.extend(js_files_in("fixtures/obfuscated"));
    inputs.extend(
        js_files_in("fixtures/obfuscator-io")
            .into_iter()
            .step_by(OBFUSCATOR_STRIDE),
    );
    inputs
}

fn audited_run(options: &Options, source: &str, name: &str) -> String {
    let out = Pipeline::new(options.clone()).run(source);
    let panicked = out
        .notes
        .iter()
        .any(|note| [PANICKED, UNPACK_PANICKED].contains(&note.message.as_str()));
    assert!(!panicked, "{name} (unsafe {})", options.unsafe_transforms);
    out.code().to_string()
}

#[test]
fn every_answered_round_request_matches_the_repeat_it_replaces() {
    audit_rounds_for_tests(true);
    let inputs = audited_inputs();
    assert!(inputs.len() > 300, "{}", inputs.len());
    let before = answered_rounds_for_tests();
    for unsafe_transforms in [false, true] {
        let options = Options {
            unsafe_transforms,
            ..Options::default()
        };
        for (name, source) in &inputs {
            let first = audited_run(&options, source, name);
            audited_run(&options, &first, name);
        }
    }
    let answered = answered_rounds_for_tests() - before;
    assert!(answered > 0, "no round was answered");
    audit_rounds_for_tests(false);
}
