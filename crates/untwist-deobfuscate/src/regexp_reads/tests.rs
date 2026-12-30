use super::StaticsReads;

#[test]
fn a_read_the_code_may_do_is_possible() {
    for code in [
        "log(RegExp.$1);",
        "log(RegExp[k]);",
        "var R = RegExp; log(R.lastMatch);",
        "log(window[k].$1);",
        "log(x.constructor[k]);",
        "function g(o, k) { return o[k]; } g(RegExp, q);",
        "f(RegExp, '$1');",
        "log(Object.values(RegExp));",
        "log(Reflect.get(RegExp, k));",
        "var { ...rest } = RegExp;",
        "var rest; ({ ...rest } = RegExp);",
        "log({ ...RegExp });",
        "eval(x);",
        "eval('log(RegExp.$1)');",
        "new Function('return RegExp.$1')();",
        "setTimeout('log(RegExp.$1)', 1);",
        "var run = eval; run(x);",
        "var var",
    ] {
        assert!(StaticsReads::of(code).possible(), "{code}");
    }
}

#[test]
fn code_that_reaches_no_static_is_not_a_read() {
    for code in [
        "f(RegExp);",
        "log(o[k]);",
        "log(o.$1);",
        "log(typeof RegExp, o[k]);",
        "log(x instanceof RegExp, o[k]);",
        "log(new RegExp('a').source, o[k]);",
        "log(RegExp.prototype);",
        "log(RegExp['proto' + 'type']);",
        "eval('1 + 1');",
        "setTimeout(function () {}, k);",
    ] {
        assert!(!StaticsReads::of(code).possible(), "{code}");
    }
}

#[test]
fn a_value_and_a_key_in_two_inputs_make_a_read_together() {
    let hands_on = StaticsReads::of("f(RegExp);");
    let reads_a_key = StaticsReads::of("log(o[k]);");
    assert!(hands_on.joined(reads_a_key).possible());
    assert!(!hands_on.joined(hands_on).possible());
}
