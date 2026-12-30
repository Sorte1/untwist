use std::sync::mpsc::channel;
use std::thread;
use std::time::Duration;

use super::all_end;

const LONGEST: Duration = Duration::from_secs(30);
const ROOM_FOR_THE_PARSER: usize = 256 << 20;
const CHAINS: [usize; 2] = [30, 2_000];
const READS_ITS_PARAMETER: &str = "for (var o = 0, x; x = p.charAt(o++); ) {}";

fn answered(body: String) -> bool {
    let (sender, receiver) = channel();
    let shown = body.chars().take(200).collect::<String>();
    let asked = thread::Builder::new()
        .stack_size(ROOM_FOR_THE_PARSER)
        .spawn(move || sender.send(all_end(&body)));
    assert!(asked.is_ok(), "{asked:?}");
    match receiver.recv_timeout(LONGEST) {
        Ok(answer) => answer,
        Err(error) => panic!("{error}: {shown}"),
    }
}

fn chain(length: usize, first: &str, link: impl Fn(usize) -> String, last: &str) -> String {
    let links = (1..=length).map(link).collect::<String>();
    format!("{first}{links}{}", last.replace('#', &length.to_string()))
}

fn passed_twice(length: usize, given: &str) -> String {
    chain(
        length,
        &format!("var z0 = function (p) {{ {READS_ITS_PARAMETER} }}; "),
        |at| {
            let before = at - 1;
            format!("var z{at} = function (p) {{ z{before}(p); z{before}(p); }}; ")
        },
        &format!("z#({given});"),
    )
}

fn returned_twice(length: usize, value: &str) -> String {
    chain(
        length,
        &format!("var y0 = function () {{ return {value}; }}; "),
        |at| {
            let before = at - 1;
            format!("var y{at} = function () {{ if (k) {{ return y{before}(); }} return y{before}(); }}; ")
        },
        "var p = y#(); for (i = 0; c = p.charAt(i++); ) {}",
    )
}

fn added_twice(length: usize, value: &str) -> String {
    chain(
        length,
        &format!("var s0 = {value}; "),
        |at| format!("var s{at} = s{0} + s{0}; ", at - 1),
        "for (i = 0; c = s#.charAt(i++); ) {}",
    )
}

fn numbered_twice(length: usize, value: &str) -> String {
    chain(
        length,
        &format!("var l = A(); var n0 = {value}; "),
        |at| format!("var n{at} = n{0} + n{0}; ", at - 1),
        "var p = l[n#]; for (i = 0; c = p.charAt(i++); ) {}",
    )
}

#[test]
fn a_helper_that_passes_its_parameter_to_itself_is_not_proven() {
    for body in [
        "var z = function (p, q) { if (q > 0) { z(p, q - 1); } # }; z('abc', 2);",
        "var z = function (p) { if (k) { z(p); } # }; z('abc');",
        "function z(p) { if (k) { z(p); } # } z('abc');",
        "var y = function (p) { if (k) { z(p); } }; var z = function (p) { y(p); # }; z('abc');",
        "var y = function (q) { if (q) { return y(q - 1); } return 'abc'; }; var z = function (p) { # }; z(y(2));",
        "var y = function () { return z(); }; var z = function () { return y(); }; var g = function (p) { # }; g(y());",
        "f.dec = function (p) { if (k) { f.dec(p); } # }; f.dec('abc');",
    ] {
        assert!(!answered(body.replace('#', READS_ITS_PARAMETER)), "{body}");
    }
}

#[test]
fn a_helper_that_passes_another_text_to_itself_is_proven() {
    let body = "var z = function (p) { if (k) { z('x'); } # }; z('abc');";
    assert!(answered(body.replace('#', READS_ITS_PARAMETER)));
}

#[test]
fn chains_that_double_at_each_step_are_answered_at_once() {
    let [short, long] = CHAINS;
    for build in [passed_twice, returned_twice, added_twice] {
        assert!(answered(build(short, "'abc'")));
        assert!(!answered(build(short, "[]")));
        assert!(!answered(build(long, "'abc'")));
        assert!(!answered(build(long, "[]")));
    }
    assert!(answered(numbered_twice(short, "1")));
    assert!(!answered(numbered_twice(short, "k")));
    assert!(!answered(numbered_twice(long, "1")));
}

#[test]
fn one_value_shared_by_two_names_is_still_a_text() {
    assert!(all_end(
        "var u = 'a', v = u.slice(1), w = u.slice(2), p; p = v; p = w; for (i = 0; c = w.charAt(i++); ) {}"
    ));
}

#[test]
fn deep_nesting_is_answered_at_once() {
    let deep = 3_000;
    for (open, close) in [
        ("function g() { var # = 1; ", "}"),
        ("for (var # = 0; # < 1; #++) { ", "}"),
    ] {
        let opened = (0..deep)
            .map(|at| open.replace('#', &format!("v{at}")))
            .collect::<String>();
        let loops = "for (i = 0; i < 1; i++) {}";
        let body = format!("{loops}{opened}{}", close.repeat(deep));
        assert!(!answered(body));
    }
    let keys = format!(
        "var l = A(), p = {}0{};",
        "l[".repeat(deep),
        "]".repeat(deep)
    );
    assert!(!answered(format!(
        "{keys} for (i = 0; c = p.charAt(i++); ) {{}}"
    )));
}

#[test]
fn a_proof_that_needs_too_many_steps_is_given_up() {
    let calls = |count: usize| {
        let calls = "z(u);".repeat(count);
        format!(
            "var u = 'a'; {} var z = function (p) {{ {READS_ITS_PARAMETER} }}; {calls}",
            "u = 'b';".repeat(count)
        )
    };
    assert!(answered(calls(20)));
    assert!(!answered(calls(3_000)));
}

#[test]
fn a_long_sum_of_texts_is_answered() {
    let sum = "'a' + ".repeat(5_000);
    assert!(answered(format!(
        "var u = {sum}'a'; for (i = 0; i < u.length; i++) {{}}"
    )));
}

#[test]
fn many_short_proofs_are_not_one_deep_proof() {
    let loops = (0..400)
        .map(|at| {
            format!("var w{at} = 'a'; for (var o{at} = 0; o{at} < w{at}.length; o{at}++) {{}} ")
        })
        .collect::<String>();
    assert!(answered(loops));
}
