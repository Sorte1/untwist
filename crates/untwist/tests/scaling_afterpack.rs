mod common;

use common::scaling::assert_scales_linearly;
use untwist::Options;

#[test]
fn a_long_opaque_prelude_is_scanned_in_linear_time() {
    assert_scales_linearly(
        "opaque prelude with many steps",
        2_000,
        |count| {
            format!(
                "(()=>{{var i=+globalThis.undefined>>>4,m=i;{}console.log(m);}})();",
                "m=m*4885+34609>>>0;".repeat(count)
            )
        },
        Options::default,
    );
}
