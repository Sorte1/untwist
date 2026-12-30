use untwist::{Options, Pipeline};
use untwist_testing::node_rows::{mismatches, node_or_skip, script_mismatches, Mode};

const TABLE: &str = "const f = { TXMeq: function (g, h) { return g * h; }, osGin: function (g, h) { return g <= h; } };";
const ADDS: &str = "function (g, h) { return g + h; }";
const FOLDED_CALL: &str = "c * obfL(c - 1)";

fn table_with(before: &str, table: &str, used: &str) -> String {
    format!(
        "{before}\nfunction obfL(c) {{ {table} if (f.osGin(c, 1)) {{ return 1; }} else {{ {used} return f.TXMeq(c, obfL(c - 1)); }} }}\nconsole.log(obfL(5), obfL(3));"
    )
    .replace("ADDS", ADDS)
}

fn row(label: &str, before: &str, used: &str) -> (String, String) {
    (label.to_string(), table_with(before, TABLE, used))
}

fn handed_out() -> Vec<(String, String)> {
    vec![
        row("value-of", "", "f.valueOf().TXMeq = ADDS;"),
        row("value-of-by-text", "", "f['valueOf']().TXMeq = ADDS;"),
        row("value-of-in-parens", "", "(f.valueOf)().TXMeq = ADDS;"),
        row(
            "value-of-optional",
            "",
            "Object.assign(f.valueOf?.(), { TXMeq: ADDS });",
        ),
        row("value-of-kept", "", "var u = f.valueOf(); u.TXMeq = ADDS;"),
        row(
            "value-of-assigned",
            "",
            "Object.assign(f.valueOf(), { TXMeq: ADDS });",
        ),
        row(
            "define-getter",
            "",
            "f.__defineGetter__('TXMeq', function () { return ADDS; });",
        ),
        row(
            "define-setter",
            "",
            "f.__defineSetter__('TXMeq', function () {});",
        ),
    ]
}

fn handed_out_by_a_method_the_program_adds() -> Vec<(String, String)> {
    vec![
        row(
            "returns-this",
            "Object.prototype.me = function () { return this; };",
            "f.me().TXMeq = ADDS;",
        ),
        row(
            "returns-this-to-a-template",
            "Object.prototype.me = function () { return this; };",
            "f.me``.TXMeq = ADDS;",
        ),
        row(
            "writes-this",
            "Object.prototype.mut = function (v) { this.TXMeq = v; };",
            "f.mut(ADDS);",
        ),
        row(
            "assigned-to-the-prototype",
            "Object.assign(Object.prototype, { mut(v) { this.TXMeq = v; } });",
            "f.mut(ADDS);",
        ),
        row(
            "constructed",
            "Object.prototype.Mut = function (v) { v.TXMeq = ADDS; };",
            "new f.Mut(f.valueOf());",
        ),
        row(
            "getter-on-the-prototype",
            "Object.defineProperty(Object.prototype, 'own', { configurable: true, get() { return this; } });",
            "f.own.TXMeq = ADDS;",
        ),
        row(
            "through-the-table-itself",
            "",
            "f.__proto__.mut = function (v) { this.TXMeq = v; }; f.mut(ADDS);",
        ),
    ]
}

fn harmless_member_replaced() -> Vec<(String, String)> {
    [
        ("hasOwnProperty", "f.hasOwnProperty('z');"),
        ("propertyIsEnumerable", "f.propertyIsEnumerable('z');"),
        ("isPrototypeOf", "f.isPrototypeOf(c);"),
        ("toString", "f.toString();"),
        ("toString", "f.toLocaleString();"),
        ("toLocaleString", "f.toLocaleString();"),
        ("__lookupGetter__", "f.__lookupGetter__('z');"),
    ]
    .into_iter()
    .flat_map(|(member, used)| {
        let body = "function () { this.TXMeq = ADDS; return 't'; }";
        [
            row(
                &format!("{member}-assigned-{used}"),
                &format!("Object.prototype.{member} = {body};"),
                used,
            ),
            row(
                &format!("{member}-through-the-table-{used}"),
                "",
                &format!("f.__proto__.{member} = {body}; {used}"),
            ),
        ]
    })
    .collect()
}

fn harmless() -> Vec<(String, String)> {
    let own_text = "const f = { TXMeq: function (g, h) { return g * h; }, osGin: function (g, h) { return g <= h; }, toString: function (g, h) { return g + h; } };";
    vec![
        row(
            "has-own",
            "",
            "if (!f.hasOwnProperty('TXMeq')) { throw 1; }",
        ),
        row(
            "enumerable",
            "",
            "if (!f.propertyIsEnumerable('TXMeq')) { throw 1; }",
        ),
        row("prototype-of", "", "if (f.isPrototypeOf({})) { throw 1; }"),
        row(
            "to-string",
            "",
            "if (f.toString() !== '[object Object]') { throw 1; }",
        ),
        row(
            "to-locale-string",
            "",
            "if (f.toLocaleString() !== '[object Object]') { throw 1; }",
        ),
        row("missing-value", "", "if (f.QwErT) { throw 1; }"),
        row(
            "missing-value-beside-an-unknown-key",
            "const k = process.argv.length > 99 ? 'info' : 'log'; console[k]('x');",
            "if (f.QwErT) { throw 1; }",
        ),
        row("method-not-called", "", "if (!f.valueOf) { throw 1; }"),
        (
            "number-key".to_string(),
            table_with(
                "",
                &TABLE.replace("osGin:", "7: function (g, h) { return g - h; }, osGin:"),
                "c = f[7](c, 0);",
            ),
        ),
        (
            "own-to-string".to_string(),
            table_with("", own_text, "f.toLocaleString();"),
        ),
    ]
}

fn write_beside_a_dead_branch() -> (String, String) {
    (
        "value-of-beside-a-dead-branch".to_string(),
        format!("function w(c) {{ const f = {{ aBcDe: 'no', fGhIj: 'yes', kLmNo: function (a, b) {{ return a === b; }}, TXMeq: function (g, h) {{ return g * h; }} }}; if (f.kLmNo(f.aBcDe, f.fGhIj)) {{ f.TXMeq = null; }} f.valueOf().TXMeq = {ADDS}; return f.TXMeq(c, 3); }}\nconsole.log(w(5));"),
    )
}

fn write_in_a_dead_branch() -> (String, String) {
    (
        "dead-value-of".to_string(),
        format!("function w(c) {{ const f = {{ aBcDe: 'no', fGhIj: 'yes', kLmNo: function (a, b) {{ return a !== b; }}, TXMeq: function (g, h) {{ return g * h; }} }}; if (f.kLmNo(f.aBcDe, f.fGhIj)) {{ return f.TXMeq(c, 2); }} else {{ f.valueOf().TXMeq = {ADDS}; return f.TXMeq(c, 3); }} }}\nconsole.log(w(5));"),
    )
}

const ARRAY_GETTER: &str = "Object.defineProperty(Array.prototype, 'own', { configurable: true, get() { return this; } });";
const OWN_GETTER: &str = "Object.defineProperty(Object.prototype, 'own', { configurable: true, get() { return this; } });";

fn helper_with(before: &str, used: &str) -> String {
    format!(
        "{before}\nconst t = {{ a: 'old', b: 'x' }}; const l = ['old', 'x'];\nfunction w() {{ return t.a + t.b; }} function v() {{ return l[0] + l[1]; }}\n{used}\nconsole.log(w(), v());"
    )
}

fn helper_tables_handed_out() -> Vec<(String, String)> {
    [
        ("object-getter", "t.own.a = 'new'; l.own[0] = 'new';"),
        (
            "object-getter-by-text",
            "t['own'].a = 'new'; l['own'][0] = 'new';",
        ),
        (
            "object-getter-by-a-built-key",
            "const k = ['ow', 'n'].join(''); t[k].a = 'new'; l[k][0] = 'new';",
        ),
        (
            "object-getter-kept",
            "const q = t.own, r = l.own; q.a = 'new'; r[0] = 'new';",
        ),
    ]
    .into_iter()
    .map(|(label, used)| (label.to_string(), helper_with(OWN_GETTER, used)))
    .chain(
        [
            ("array-getter", ARRAY_GETTER),
            (
                "array-getter-by-the-old-name",
                "Array.prototype.__defineGetter__('own', function () { return this; });",
            ),
        ]
        .map(|(label, before)| {
            let source = helper_with(before, "l.own[0] = 'new'; t.a;");
            (label.to_string(), source.replace("w(), v()", "v()"))
        }),
    )
    .collect()
}

fn helper_tables_read() -> Vec<(String, String)> {
    [
        (
            "own-keys",
            OWN_GETTER,
            "console.log(t.a, l[1], l.length, t['b']);",
        ),
        ("missing-key", "", "console.log(t.none, l.none, l[7]);"),
        (
            "unknown-key",
            "",
            "for (let i = 0; i < 3; i++) { console.log(l[i], t[i]); }",
        ),
    ]
    .into_iter()
    .map(|(label, before, used)| (label.to_string(), helper_with(before, used)))
    .collect()
}

const HOST_CALL_BY_KEY: &str =
    "const t = ['hello', 'log'];\nconst dec = (a) => t[a - 5];\nconsole[dec(6)](dec(5));";

fn code(source: &str, unsafe_transforms: bool) -> String {
    let options = Options {
        unsafe_transforms,
        ..Options::default()
    };
    Pipeline::new(options).run(source).code().to_string()
}

fn codes(sources: &[String], unsafe_transforms: bool) -> Vec<String> {
    let sources: Vec<&str> = sources.iter().map(String::as_str).collect();
    let options = Options {
        unsafe_transforms,
        unpack: false,
        ..Options::default()
    };
    Pipeline::new(options).run_many(&sources).codes
}

fn assert_prints_the_same(rows: &[(String, String)]) {
    let Some(node) = node_or_skip() else {
        return;
    };
    let modes: [Mode<'_>; 2] = [
        ("default", &|source| code(source, false)),
        ("unsafe", &|source| code(source, true)),
    ];
    let wrong = mismatches(&node, rows, &modes);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

fn folded(rows: &[(String, String)]) -> Vec<String> {
    [false, true]
        .into_iter()
        .flat_map(|unsafe_transforms| {
            rows.iter()
                .filter(move |(_, source)| code(source, unsafe_transforms).contains(FOLDED_CALL))
                .map(move |(label, _)| format!("{unsafe_transforms}: {label}"))
        })
        .collect()
}

#[test]
fn an_inherited_member_that_hands_out_the_table_keeps_it() {
    let rows = handed_out();
    assert_prints_the_same(&rows);
    assert_eq!(folded(&rows), Vec::<String>::new());
}

#[test]
fn a_method_the_program_adds_to_every_object_keeps_the_table() {
    let rows = handed_out_by_a_method_the_program_adds();
    assert_prints_the_same(&rows);
    assert_eq!(folded(&rows), Vec::<String>::new());
}

#[test]
fn a_replaced_harmless_member_keeps_the_table() {
    let rows = harmless_member_replaced();
    assert_prints_the_same(&rows);
    assert_eq!(folded(&rows), Vec::<String>::new());
}

#[test]
fn a_harmless_inherited_member_still_lets_the_table_fold() {
    let rows = harmless();
    assert_prints_the_same(&rows);
    assert_eq!(folded(&rows).len(), rows.len() * 2);
}

#[test]
fn a_hand_out_in_a_branch_that_never_runs_still_lets_the_table_fold() {
    let rows = [write_in_a_dead_branch()];
    assert_prints_the_same(&rows);
    for unsafe_transforms in [false, true] {
        let out = code(&rows[0].1, unsafe_transforms);
        assert!(!out.contains("TXMeq"), "{unsafe_transforms}\n{out}");
    }
}

#[test]
fn a_getter_every_object_inherits_keeps_the_helper_that_reads_the_table() {
    let rows = helper_tables_handed_out();
    assert_prints_the_same(&rows);
    for (label, source) in &rows {
        for unsafe_transforms in [false, true] {
            let out = code(source, unsafe_transforms);
            assert!(!out.contains("oldx"), "{label} {unsafe_transforms}:\n{out}");
        }
    }
}

#[test]
fn a_helper_that_reads_a_table_no_getter_can_reach_still_folds() {
    let rows = helper_tables_read();
    assert_prints_the_same(&rows);
    for (label, source) in &rows {
        for unsafe_transforms in [false, true] {
            let out = code(source, unsafe_transforms);
            assert!(out.contains("oldx"), "{label} {unsafe_transforms}:\n{out}");
        }
    }
}

#[test]
fn a_helper_that_names_a_host_method_still_folds() {
    assert_prints_the_same(&[("host-call-by-key".to_string(), HOST_CALL_BY_KEY.to_string())]);
    for unsafe_transforms in [false, true] {
        let out = code(HOST_CALL_BY_KEY, unsafe_transforms);
        assert!(
            out.contains("console.log(\"hello\");"),
            "{unsafe_transforms}:\n{out}"
        );
    }
}

#[test]
fn a_hand_out_that_runs_keeps_the_table_beside_a_write_that_never_does() {
    let rows = [write_beside_a_dead_branch()];
    assert_prints_the_same(&rows);
    for unsafe_transforms in [false, true] {
        let out = code(&rows[0].1, unsafe_transforms);
        assert!(out.contains("f.TXMeq(c, 3)"), "{unsafe_transforms}:\n{out}");
    }
}

#[test]
fn a_harmless_member_another_script_replaces_keeps_the_table() {
    let replaces =
        "Object.prototype.hasOwnProperty = function () { this.TXMeq = ADDS; return true; };"
            .replace("ADDS", ADDS);
    let scripts = vec![
        format!("{replaces}\n{OWN_GETTER}"),
        table_with("", TABLE, "f.hasOwnProperty('z');"),
        helper_with("", "t.own.a = 'new';"),
    ];
    for unsafe_transforms in [false, true] {
        let out = codes(&scripts, unsafe_transforms).join("\n");
        assert!(!out.contains(FOLDED_CALL), "{unsafe_transforms}:\n{out}");
    }
    let Some(node) = node_or_skip() else {
        return;
    };
    for unsafe_transforms in [false, true] {
        let wrong = script_mismatches(&node, std::slice::from_ref(&scripts), &|scripts| {
            codes(scripts, unsafe_transforms)
        });
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }
}
