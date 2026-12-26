use untwist::{Options, Pipeline};
use untwist_testing::node::printed_by_node;

const FIXED_SET: &str = include_str!("data/v8_key_order.tsv");
const NAMES: [&str; 3] = ["a", "d", "[\"a\"]"];
const LEADS: [&str; 4] = ["", "...s,", "c:1,...s,", "...s,...t,"];
const SEPARATORS: [&str; 5] = ["", "d:0,", "...t,", "[k]:0,", "[\"e\"]:0,"];
const SHOW: &str = "function show(o){return Reflect.ownKeys(o).map((p)=>{const v=Object.getOwnPropertyDescriptor(o,p);return p+(v.get?\"g\":v.set?\"s\":typeof v.value==\"function\"?\"m\":v.value)}).join()}";

fn definitions(key: &str, value: usize) -> [String; 4] {
    [
        format!("{key}:{value}"),
        format!("{key}(){{}}"),
        format!("get {key}(){{return {value}}}"),
        format!("set {key}(v){{}}"),
    ]
}

fn literals() -> Vec<String> {
    let mut literals = Vec::new();
    for lead in LEADS {
        for between in SEPARATORS {
            for (first, second) in NAMES.iter().flat_map(|a| NAMES.map(|b| (*a, b))) {
                for one in definitions(first, 1) {
                    for two in definitions(second, 2) {
                        literals.push(format!("{{{lead}{one},{between}{two},f:3}}"));
                    }
                }
            }
        }
    }
    literals
}

fn program() -> String {
    let rows: Vec<String> = literals()
        .iter()
        .map(|literal| format!("show({literal})"))
        .collect();
    format!(
        "{SHOW}\nfunction run(s,t,k){{return [\n{}\n]}}\nconsole.log(JSON.stringify(run({{b:1}},{{g:1,a:9}},\"k\")));\n",
        rows.join(",\n")
    )
}

fn output(source: &str, unsafe_transforms: bool) -> String {
    let options = Options {
        unsafe_transforms,
        ..Options::default()
    };
    Pipeline::new(options).run(source).code().to_string()
}

#[test]
fn v8_lists_every_repeated_or_accessor_key_where_it_lists_the_input_key() {
    let source = program();
    let Some(expected) = printed_by_node(&source) else {
        return;
    };
    assert!(expected.len() > 10_000, "node printed {expected:?}");
    for unsafe_transforms in [false, true] {
        assert_eq!(
            printed_by_node(&output(&source, unsafe_transforms)).as_ref(),
            Some(&expected),
            "unsafe: {unsafe_transforms}"
        );
    }
}

fn fixed_set() -> (String, String) {
    let (literals, orders): (Vec<&str>, Vec<&str>) = FIXED_SET
        .lines()
        .filter_map(|row| row.split_once('\t'))
        .unzip();
    assert_eq!(literals.len(), 400);
    let rows: Vec<String> = literals
        .iter()
        .map(|literal| format!("Reflect.ownKeys({literal}).join()"))
        .collect();
    let program = format!("console.log([\n{}\n].join(\"\\n\"));\n", rows.join(",\n"));
    (program, orders.join("\n"))
}

#[test]
fn v8_lists_the_keys_of_the_fixed_set_in_the_recorded_order() {
    let (source, orders) = fixed_set();
    let Some(input) = printed_by_node(&source) else {
        return;
    };
    assert_eq!(input.trim_end(), orders, "the rule and this V8 differ");
    for unsafe_transforms in [false, true] {
        let printed = printed_by_node(&output(&source, unsafe_transforms));
        assert_eq!(
            printed.as_deref().map(str::trim_end),
            Some(orders.as_str()),
            "unsafe: {unsafe_transforms}"
        );
    }
}
