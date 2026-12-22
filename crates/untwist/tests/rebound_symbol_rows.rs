use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{self, node_or_skip};

const FAKE: &str = "{ hasInstance: \"constructor\" }";

const REBINDS: [&str; 14] = [
    "Symbol = FAKE;",
    "({ Symbol } = { Symbol: FAKE });",
    "[Symbol] = [FAKE];",
    "for (Symbol of [FAKE]);",
    "Symbol &&= FAKE;",
    "globalThis.Symbol = FAKE;",
    "globalThis[\"Symbol\"] = FAKE;",
    "const n = \"Symbol\"; globalThis[n] = FAKE;",
    "const n = \"Symbol\"; [globalThis[n]] = [FAKE];",
    "Object.assign(globalThis, { Symbol: FAKE });",
    "Object.defineProperty(globalThis, \"Symbol\", { value: FAKE });",
    "Reflect.set(globalThis, \"Symbol\", FAKE);",
    "var Symbol = FAKE;",
    "{ function Symbol() {} } Symbol.hasInstance = \"constructor\";",
];

const USES: [&str; 4] = [
    "\"\"[Symbol.hasInstance].prototype.concat = () => \"patched\"; console.log(\"a\".concat(\"b\"));",
    "(() => {})[Symbol.hasInstance](\"atob = () => 'patched'\")(); console.log(atob(\"YQ==\"));",
    "(() => {})[globalThis.Symbol.hasInstance](\"decodeURIComponent = () => 'patched'\")(); console.log(decodeURIComponent(\"%41\"));",
    "\"\"[Symbol.hasInstance].fromCharCode = () => \"patched\"; console.log(String.fromCharCode(65));",
];

const MADE_KEYS: [&str; 4] = [
    "const q = Symbol(); USE",
    "const q = globalThis.Symbol(); USE",
    "let q; q = Symbol(); USE",
    "var q = Symbol(\"d\"); USE",
];

fn default_lane(source: &str) -> String {
    Pipeline::new(Options::default())
        .run(source)
        .code()
        .to_string()
}

fn node_equal(rows: &[(String, String)]) {
    let Some(node) = node_or_skip() else {
        return;
    };
    let wrong = node_rows::mismatches(&node, rows, &[("default", &default_lane)]);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn an_instance_check_key_read_off_a_rebound_symbol_names_any_member() {
    let mut rows = Vec::new();
    for rebind in REBINDS {
        for used in USES {
            let source = format!("{} {used}", rebind.replace("FAKE", FAKE));
            rows.push((format!("rebound-{}.js", rows.len()), source));
        }
    }
    node_equal(&rows);
}

#[test]
fn a_key_made_by_a_rebound_symbol_names_any_member() {
    let used = "\"\"[q].prototype.concat = () => \"patched\"; console.log(\"a\".concat(\"b\"));";
    let mut rows = Vec::new();
    for rebind in REBINDS {
        for made in MADE_KEYS {
            let source = format!(
                "{} {}",
                rebind.replace("FAKE", "() => \"constructor\""),
                made.replace("USE", used)
            );
            rows.push((format!("made-{}.js", rows.len()), source));
        }
    }
    node_equal(&rows);
}

#[test]
fn a_deleted_symbol_prints_like_node() {
    let rows = ["delete Symbol;", "delete globalThis.Symbol;"].map(|delete| {
        let source = format!(
            "{delete} globalThis.Symbol = {FAKE}; {} {}",
            USES[0], "console.log(typeof Symbol);"
        );
        ("deleted.js".to_string(), source)
    });
    node_equal(&rows);
}
