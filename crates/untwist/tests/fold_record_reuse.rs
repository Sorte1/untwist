use untwist::{Options, Pipeline};
use untwist_core::pass::skip::audit_skips_for_tests;

const MERGED: &str = "fixtures/obfuscator-plugins/webpack-prod-heavy--strings-1.js";

fn source() -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(MERGED);
    std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{MERGED}: {error}"))
}

#[test]
fn a_merged_object_retires_a_reused_code_text_record() {
    let options = Options {
        unsafe_transforms: true,
        ..Options::default()
    };
    audit_skips_for_tests(true);
    let out = Pipeline::new(options).run(&source());
    audit_skips_for_tests(false);
    assert!(out.panicked.is_empty(), "{MERGED}: the skip audit fired");
    let code = out.codes.join("\n");
    assert!(
        code.contains("console.log(true, \"....padded\", \"trim me|\")"),
        "{MERGED}: the chains after the merge were left unfolded"
    );
}
