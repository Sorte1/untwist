use untwist_testing::{assert_transform, transform, Allocator};
use untwist_unminify::computed_properties::boxed;

#[test]
fn member_expression() {
    assert_transform!(
        r#"require("foo")["default"]?.["_"];"#,
        [boxed],
        @r#"require("foo").default?._;"#
    );
}

#[test]
fn object() {
    assert_transform!(r#"const x = { ["foo"](){}, ["bar"]: 1 };"#, [boxed], @r"
    const x = {
      foo() {},
      bar: 1
    };
    ");
}

#[test]
fn class() {
    assert_transform!(r#"class Foo { ["foo"](){} ["bar"] = 1; }"#, [boxed], @r"
    class Foo {
      foo() {}
      bar = 1;
    }
    ");
}

#[test]
fn ignore_invalid_identifier() {
    assert_transform!(
        r#"console["1"]("hello");"#,
        [boxed],
        @r#"console["1"]("hello");"#
    );
}

#[test]
fn ignore_proto_property() {
    assert_transform!(
        r#"const x = { ["__proto__"]: 1 };"#,
        [boxed],
        @r#"const x = { ["__proto__"]: 1 };"#
    );
}

#[test]
fn assignment_target() {
    assert_transform!(r#"a["class"] = b;"#, [boxed], @"a.class = b;");
}

#[test]
fn ignore_constructor_method() {
    assert_transform!(r#"class Foo { ["constructor"](){} }"#, [boxed], @r#"
    class Foo {
      ["constructor"]() {}
    }
    "#);
}

#[test]
fn ignore_constructor_field() {
    assert_transform!(r#"class A { ["constructor"] = 1; }"#, [boxed], @r#"
    class A {
      ["constructor"] = 1;
    }
    "#);
}

#[test]
fn ignore_static_prototype_method() {
    assert_transform!(r#"class B { static ["prototype"]() {} }"#, [boxed], @r#"
    class B {
      static ["prototype"]() {}
    }
    "#);
}

#[test]
fn uncompute_other_class_method() {
    assert_transform!(r#"class C { ["x"]() {} }"#, [boxed], @r"
    class C {
      x() {}
    }
    ");
}

#[test]
fn uncompute_constructor_object_property() {
    assert_transform!(r#"({ ["constructor"]: 1 });"#, [boxed], @"({ constructor: 1 });");
}

#[test]
fn uncompute_non_static_prototype_method() {
    assert_transform!(r#"class A { ["prototype"]() {} }"#, [boxed], @r"
    class A {
      prototype() {}
    }
    ");
}

#[test]
fn uncompute_prototype_object_property() {
    assert_transform!(r#"({ ["prototype"]: 1 });"#, [boxed], @"({ prototype: 1 });");
}

#[test]
fn update_expression_target() {
    assert_transform!(r#"a["pos"]++;"#, [boxed], @"a.pos++;");
}

#[test]
fn prefix_update_expression_target() {
    assert_transform!(r#"--this["_nActive"];"#, [boxed], @"--this._nActive;");
}

#[test]
fn ignore_invalid_identifier_update_target() {
    assert_transform!(r#"a["1"]++;"#, [boxed], @r#"a["1"]++;"#);
}

fn plain(source: &str) -> String {
    transform(&Allocator::default(), source, &[boxed])
}

const KEPT: [(&str, &str); 9] = [
    (
        r#"({...s,["a"]:1,d:1,["a"]:2})"#,
        r#"({...s,a:1,d:1,["a"]:2});"#,
    ),
    (
        r#"({...s,a:1,d:1,["a"]:2})"#,
        r#"({...s,a:1,d:1,["a"]:2});"#,
    ),
    (
        r#"({...s,["a"]:1,d:1,a:2})"#,
        r#"({...s,["a"]:1,d:1,a:2});"#,
    ),
    (
        r#"({...s,["a"]:1,...t,["a"]:2,["e"]:3})"#,
        r#"({...s,a:1,...t,["a"]:2,e:3});"#,
    ),
    (
        r#"({...s,["a"]:1,[k]:1,["a"]:2,d:1,["a"]:3})"#,
        r#"({...s,a:1,[k]:1,["a"]:2,d:1,["a"]:3});"#,
    ),
    (
        r#"({...s,get ["a"](){},d:1})"#,
        r#"({...s,get ["a"](){},d:1});"#,
    ),
    (
        r#"({...s,get a(){},["k"]:1,d:1})"#,
        r#"({...s,get a(){},["k"]:1,d:1});"#,
    ),
    (
        r#"({...s,["a"](){},"d":1,["a"](){}})"#,
        r#"({...s,a(){},"d":1,["a"](){}});"#,
    ),
    (
        r#"({...{},["a"]:1,d:1,["a"]:2})"#,
        r#"({...{},a:1,d:1,["a"]:2});"#,
    ),
];

const REMOVED: [(&str, &str); 12] = [
    (
        r#"({...s,get ["a"](){},get k(){},set a(v){}})"#,
        "({...s,get a(){},get k(){},set a(v){}});",
    ),
    (
        r#"({...s,get ["a"](){},__proto__:p})"#,
        "({...s,get a(){},__proto__:p});",
    ),
    (r#"({["a"]:1,d:1,["a"]:2})"#, "({a:1,d:1,a:2});"),
    (
        r#"({c:1,...s,["a"]:1,d:1,["a"]:2})"#,
        "({c:1,...s,a:1,d:1,a:2});",
    ),
    (
        r#"({[k]:1,...s,["a"]:1,d:1,["a"]:2})"#,
        "({[k]:1,...s,a:1,d:1,a:2});",
    ),
    (r#"({...s,["a"]:1,["d"]:1})"#, "({...s,a:1,d:1});"),
    (r#"({...s,["a"]:1,["a"]:2,d:1})"#, "({...s,a:1,a:2,d:1});"),
    (r#"({["a"]:1,...s})"#, "({a:1,...s});"),
    (r#"({...s,d:1,get ["a"](){}})"#, "({...s,d:1,get a(){}});"),
    (r#"({...s,get ["a"](){},...t})"#, "({...s,get a(){},...t});"),
    (
        r#"({...s,...t,get ["a"](){},d:1})"#,
        "({...s,...t,get a(){},d:1});",
    ),
    (r#"({get ["a"](){},d:1})"#, "({get a(){},d:1});"),
];

#[test]
fn a_key_keeps_its_brackets_where_v8_would_list_it_elsewhere_without() {
    for (source, expected) in KEPT {
        assert_eq!(plain(source), plain(expected), "{source}");
        assert!(plain(expected).contains("[\""), "{source}");
    }
}

#[test]
fn a_key_loses_its_brackets_where_v8_lists_it_alike() {
    for (source, expected) in REMOVED {
        assert_eq!(plain(source), plain(expected), "{source}");
        assert!(!plain(source).contains("[\""), "{source}");
    }
}

#[test]
fn a_large_literal_v8_clones_is_plain_without_a_repeat_and_kept_with_one() {
    let members: String = (0..5000).map(|n| format!("[\"k{n}\"]:{n},")).collect();
    let single = plain(&format!("({{...s,{members}}})"));
    assert!(!single.contains("[\""));
    let repeated = plain(&format!("({{...s,{members}[\"k0\"]:1}})"));
    assert!(repeated.contains("[\"k0\"]: 1"));
}

fn repeated_literal(keys: usize) -> String {
    let members: String = (0..keys).map(|n| format!("[\"k{n}\"]:{n},")).collect();
    format!("{{...s,{members}[\"k0\"]:1}}")
}

#[test]
fn a_literal_within_the_step_limit_keeps_only_the_brackets_v8_needs() {
    let code = plain(&format!("({})", repeated_literal(500)));
    assert_eq!(code.matches("[\"").count(), 1);
}

#[test]
fn a_literal_past_the_step_limit_keeps_every_bracket() {
    let code = plain(&format!("({})", repeated_literal(600)));
    assert_eq!(code.matches("[\"").count(), 601);
}

#[test]
fn a_file_past_the_step_limit_keeps_the_brackets_of_its_later_literals() {
    let literals = vec![repeated_literal(500); 40].join(",\n");
    let code = plain(&format!("f({literals});"));
    let brackets: Vec<usize> = code
        .split("...s")
        .skip(1)
        .map(|literal| literal.matches("[\"").count())
        .collect();
    assert_eq!(brackets.len(), 40);
    assert_eq!(brackets.first(), Some(&1));
    assert_eq!(brackets.last(), Some(&501));
}
