use super::StaticsReads;

#[test]
fn a_read_the_code_may_do_is_possible() {
    for code in [
        "log(RegExp.$1);",
        "log(RegExp[k]);",
        "var R = RegExp; log(R.lastMatch);",
        "var R = RegExp, S; S = R; log(S[k]);",
        "log(window[k].$1);",
        "log(x.constructor[k]);",
        "var C = x.constructor; log(C[k]);",
        "log(RegExp.valueOf().$1);",
        "log(RegExp.valueOf()[(function $1() {}).name]);",
        "log(RegExp.valueOf()[(class lastMatch {}).name]);",
        "log(RegExp.valueOf()[/lastMatch/.source]);",
        "class C { #lastMatch; f(o) { try { o.#lastMatch; } catch (e) { log(RegExp.valueOf()[e.message.slice(k)]); } } }",
        "RegExp.g = function () { return this.$1; }; log(RegExp.g());",
        "log(RegExp.__lookupGetter__('$1')());",
        "var k = ['constructor'][0]; log(/x/[k].$1);",
        "function g(o, k) { return o[k]; } g(RegExp, '$1');",
        "log(Object.values(RegExp));",
        "log(Reflect.get(RegExp, k));",
        "for (var k in RegExp) log(k);",
        "log(Object.keys(...RegExp));",
        "var { ...rest } = RegExp;",
        "var rest; ({ ...rest } = RegExp);",
        "log({ ...RegExp });",
        "eval('log(RegExp.$1)');",
        "eval('log(RegExp[k])');",
        "eval('log(/x/.constructor.$1)');",
        "eval('log(/x/.constructor[\"\\\\x241\"])');",
        "new Function('return RegExp.$1')();",
        "setTimeout(`log(RegExp.$1)`, 1);",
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
        "log({ $1: 1 }.$1);",
        "log(typeof RegExp, o[k]);",
        "log(x instanceof RegExp, o[k]);",
        "log(new RegExp('a').source, o[k]);",
        "log(RegExp.prototype);",
        "log(RegExp['prototype'], RegExp[0]);",
        "eval('1 + 1');",
        "setTimeout(function () {}, k);",
    ] {
        assert!(!StaticsReads::of(code).possible(), "{code}");
    }
}

#[test]
fn a_hidden_regexp_and_a_name_in_two_inputs_make_a_read_together() {
    let reaches = StaticsReads::of("globalThis.g = function (k) { return RegExp.valueOf()[k]; };");
    let names = StaticsReads::of("log('$1');");
    assert!(!reaches.possible() && !names.possible());
    assert!(reaches.joined(names).possible());
    assert!(!names.joined(names).possible());
}

#[test]
fn a_chain_of_variables_in_reverse_order_and_deep_nesting_are_searched() {
    let count = 32_000;
    let chain: String = (0..count)
        .map(|index| format!("var k{index} = k{};", index + 1))
        .collect();
    let code = format!("{chain}var k{count} = RegExp;log(k0[x]);");
    assert!(StaticsReads::of(&code).possible());
    let nested = format!("log({}1{});", "[".repeat(1_500), "]".repeat(1_500));
    assert!(!StaticsReads::of(&nested).possible());
}
