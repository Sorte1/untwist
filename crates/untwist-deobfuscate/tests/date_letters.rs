use untwist::{Options, Pipeline};

fn run(unsafe_transforms: bool, text: &str) -> String {
    let options = Options {
        unsafe_transforms,
        unpack: false,
        jsx: false,
        ..Options::default()
    };
    Pipeline::new(options).run(text).code().to_string()
}

fn layer(index: &str) -> String {
    format!(
        "Function(\"console.log('\" + (false + Function(\"return Date\")()())[{index}] + \"')\")();\n"
    )
}

#[test]
fn the_gmt_letters_of_date_text_decode_in_both_lanes() {
    for lane in [false, true] {
        for (index, letter) in [("30", "G"), ("31", "M"), ("32", "T"), ("2", "l")] {
            let code = run(lane, &layer(index));
            assert!(
                code.contains(&format!("console.log(\"{letter}\")")),
                "{index}: {code}"
            );
            assert!(!code.contains("Date"), "{index}: {code}");
        }
    }
}

#[test]
fn a_character_that_depends_on_the_clock_keeps_the_layer() {
    for index in ["5", "33", "40"] {
        let code = run(false, &layer(index));
        assert!(code.contains("return Date"), "{index}: {code}");
    }
}

#[test]
fn a_date_read_in_another_shape_keeps_the_layer() {
    let shapes = [
        "Function(\"console.log('\" + (Function(\"return Date\")()() + false)[30] + \"')\")();\n",
        "Function(\"console.log('\" + ([] + new (Function(\"return Date\")())())[30] + \"')\")();\n",
        "Function(\"console.log('\" + (false + Function(\"return Date\")()(1))[5] + \"')\")();\n",
        "Function(\"console.log('\" + typeof Function(\"return Date\")()() + \"')\")();\n",
    ];
    for shape in shapes {
        let code = run(false, shape);
        assert!(code.contains("return Date"), "{shape}: {code}");
    }
}

#[test]
fn a_rebound_date_global_is_read_like_any_call() {
    let text = "var Date = function () { return 'abcdefghijklmnopqrstuvwxyz0123456789'; };\n\
                Function(\"console.log('\" + (false + Date())[30] + \"')\")();\n";
    let code = run(false, text);
    assert!(!code.contains("console.log(\"G\")"), "{code}");
}
