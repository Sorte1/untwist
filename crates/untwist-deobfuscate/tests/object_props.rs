use untwist_testing::assert_transform;

#[test]
fn inline_property() {
    assert_transform!(
        "const a = { x: 1 };\nconsole.log(a.x);",
        [untwist_deobfuscate::object_props::boxed],
        @"console.log(1);"
    );
}

#[test]
fn inline_property_of_object_literal() {
    assert_transform!(
        "console.log(({ x: 1 }).x);",
        [untwist_deobfuscate::object_props::boxed],
        @"console.log(1);"
    );
}

#[test]
fn ignore_non_existent_properties() {
    assert_transform!(
        "const a = { x: 1 };\nconsole.log(a.__defineGetter__);",
        [untwist_deobfuscate::object_props::boxed],
        @"
    const a = { x: 1 };
    console.log(a.__defineGetter__);
    "
    );
}

#[test]
fn ignore_shared_variable_references() {
    assert_transform!(
        "const a = { x: 1 };\nfn(a);\nconsole.log(a.x);",
        [untwist_deobfuscate::object_props::boxed],
        @"
    const a = { x: 1 };
    fn(a);
    console.log(a.x);
    "
    );
}

#[test]
fn ignore_variable_assignment() {
    assert_transform!(
        "let a = { x: 1 };\na = { x: 2 };\nconsole.log(a.x);",
        [untwist_deobfuscate::object_props::boxed],
        @"
    let a = { x: 1 };
    a = { x: 2 };
    console.log(a.x);
    "
    );
}

#[test]
fn ignore_property_assignment_delete_and_update() {
    for source in [
        "const a = { x: 1 };\na.x = 2;\nconsole.log(a.x);",
        "const a = { x: 1 };\ndelete a.x;\nconsole.log(a.x);",
        "const a = { x: 1 };\na.x++;\nconsole.log(a.x);",
    ] {
        let alloc = untwist_testing::Allocator::default();
        let out =
            untwist_testing::transform(&alloc, source, &[untwist_deobfuscate::object_props::boxed]);
        assert!(out.contains("a.x"), "{source} -> {out}");
    }
}

#[test]
fn ignore_destructuring_targets() {
    for source in [
        "let a = { x: 1 };\n[a.x] = [2];\nconsole.log(a.x);",
        "let a = { x: 1 };\n({ x: a.x } = { x: 2 });\nconsole.log(a.x);",
    ] {
        let alloc = untwist_testing::Allocator::default();
        let out =
            untwist_testing::transform(&alloc, source, &[untwist_deobfuscate::object_props::boxed]);
        assert!(out.contains("a.x"), "{source} -> {out}");
    }
}

#[test]
fn the_calls_transform_argument_object_is_inlined() {
    assert_transform!(
        "function foo() {\n  var k = { c: 0x2f2, d: '0x396' };\n  return b(k.d, k.c);\n}",
        [untwist_deobfuscate::object_props::boxed],
        @r#"
    function foo() {
      return b("0x396", 754);
    }
    "#
    );
}

#[test]
fn the_last_of_two_equal_keys_is_the_value_a_declared_object_gives() {
    assert_transform!(
        "const o = { k: 1, z: 3, k: 2 };\nconsole.log(o.k, o.z);",
        [untwist_deobfuscate::object_props::boxed],
        @"console.log(2, 3);"
    );
}

#[test]
fn a_key_spelled_two_ways_gives_its_last_value() {
    assert_transform!(
        "const o = { 1: 'a', '1': 'b' };\nconsole.log(o[1]);",
        [untwist_deobfuscate::object_props::boxed],
        @r#"console.log("b");"#
    );
}

#[test]
fn the_last_of_two_equal_keys_is_the_value_an_object_literal_read_gives() {
    assert_transform!(
        "console.log(({ k: 1, k: 2 }).k);",
        [untwist_deobfuscate::object_props::boxed],
        @"console.log(2);"
    );
}

#[test]
fn a_duplicate_key_whose_other_value_runs_code_is_refused() {
    assert_transform!(
        "const o = { k: fn(), k: 2 };\nconsole.log(o.k);",
        [untwist_deobfuscate::object_props::boxed],
        @"
    const o = {
      k: fn(),
      k: 2
    };
    console.log(o.k);
    "
    );
}

#[test]
fn a_duplicate_key_with_an_accessor_is_refused() {
    assert_transform!(
        "const o = { k: 1, get k() { return 2; } };\nconsole.log(o.k);",
        [untwist_deobfuscate::object_props::boxed],
        @"
    const o = {
      k: 1,
      get k() {
        return 2;
      }
    };
    console.log(o.k);
    "
    );
}

#[test]
fn a_proto_key_is_refused() {
    assert_transform!(
        "const o = { __proto__: 'x' };\nconsole.log(o.__proto__);",
        [untwist_deobfuscate::object_props::boxed],
        @r#"
    const o = { __proto__: "x" };
    console.log(o.__proto__);
    "#
    );
}

#[test]
fn a_var_object_read_above_its_own_declaration_is_refused() {
    let alloc = untwist_testing::Allocator::default();
    let out = untwist_testing::transform(
        &alloc,
        "console.log(m.x);\nvar m = { x: 1 };",
        &[untwist_deobfuscate::object_props::boxed],
    );
    assert!(out.contains("m.x"), "{out}");
    assert!(out.contains("var m"), "{out}");
}

#[test]
fn a_const_object_read_in_its_temporal_dead_zone_is_refused() {
    let alloc = untwist_testing::Allocator::default();
    let out = untwist_testing::transform(
        &alloc,
        "console.log(m.x);\nconst m = { x: 1 };",
        &[untwist_deobfuscate::object_props::boxed],
    );
    assert!(out.contains("m.x"), "{out}");
    assert!(out.contains("const m"), "{out}");
}

#[test]
fn a_read_inside_a_hoisted_function_above_the_declaration_is_still_inlined() {
    assert_transform!(
        "function f() { return m.x; }\nvar m = { x: 1 };\nconsole.log(f());",
        [untwist_deobfuscate::object_props::boxed],
        @"
    function f() {
      return 1;
    }
    console.log(f());
    "
    );
}

#[test]
fn an_object_read_after_its_declaration_is_still_inlined() {
    assert_transform!(
        "var m = { x: 1 };\nconsole.log(m.x);",
        [untwist_deobfuscate::object_props::boxed],
        @"console.log(1);"
    );
}

#[test]
fn an_object_whose_alias_is_only_called_keeps_its_values() {
    assert_transform!(
        "function f() {\n  const o = { k: 1 };\n  if (dead()) {\n    const g = o;\n    g(2);\n    new g();\n  }\n  return o.k;\n}",
        [untwist_deobfuscate::object_props::boxed_past_called_aliases],
        @"
    function f() {
      const o = { k: 1 };
      if (dead()) {
        const g = o;
        g(2);
        new g();
      }
      return 1;
    }
    "
    );
}

#[test]
fn an_object_whose_alias_is_also_read_is_kept() {
    assert_transform!(
        "function f() {\n  const o = { k: 1 };\n  const g = o;\n  g(g);\n  return o.k;\n}",
        [untwist_deobfuscate::object_props::boxed_past_called_aliases],
        @"
    function f() {
      const o = { k: 1 };
      const g = o;
      g(g);
      return o.k;
    }
    "
    );
}

#[test]
fn an_object_that_is_also_called_or_constructed_keeps_its_values() {
    assert_transform!(
        "function f() {\n  const o = { k: 1 };\n  if (dead()) {\n    o(2);\n    new o(3);\n  }\n  return o.k;\n}",
        [untwist_deobfuscate::object_props::boxed_past_called_aliases],
        @"
    function f() {
      const o = { k: 1 };
      if (dead()) {
        o(2);
        new o(3);
      }
      return 1;
    }
    "
    );
}

#[test]
fn an_alias_is_read_past_a_constructed_object() {
    assert_transform!(
        "function f() {\n  const o = { k: 1 };\n  const p = o;\n  if (dead()) {\n    new o(3);\n  }\n  return p.k;\n}",
        [untwist_deobfuscate::object_props::boxed_past_called_aliases],
        @"
    function f() {
      const o = { k: 1 };
      if (dead()) {
        new o(3);
      }
      return 1;
    }
    "
    );
}

#[test]
fn an_alias_that_is_read_and_called_keeps_its_values() {
    assert_transform!(
        "function f() {\n  const o = { k: 1, j: 2 };\n  const p = o;\n  if (dead()) {\n    p(3);\n  }\n  return p.k + o.j;\n}",
        [untwist_deobfuscate::object_props::boxed_past_called_aliases],
        @"
    function f() {
      const o = {
        k: 1,
        j: 2
      };
      const p = o;
      if (dead()) {
        p(3);
      }
      return 1 + 2;
    }
    "
    );
}

#[test]
fn a_write_in_the_arguments_of_the_call_counts_control() {
    assert_transform!(
        "function f() {\n  const o = { k: 1 };\n  try {\n    o(o.k = 2);\n  } catch {}\n  return o.k;\n}",
        [untwist_deobfuscate::object_props::boxed_past_called_aliases],
        @"
    function f() {
      const o = { k: 1 };
      try {
        o(o.k = 2);
      } catch {}
      return o.k;
    }
    "
    );
}

#[test]
fn an_escape_in_the_arguments_of_the_call_counts_control() {
    assert_transform!(
        "function f() {\n  const o = { k: 1 };\n  try {\n    new o(g(o));\n  } catch {}\n  return o.k;\n}",
        [untwist_deobfuscate::object_props::boxed_past_called_aliases],
        @"
    function f() {
      const o = { k: 1 };
      try {
        new o(g(o));
      } catch {}
      return o.k;
    }
    "
    );
}

#[test]
fn a_method_call_passes_the_object_on_control() {
    assert_transform!(
        "function f() {\n  const o = { k: 1 };\n  const p = o;\n  o.toString();\n  return p.k;\n}",
        [untwist_deobfuscate::object_props::boxed_past_called_aliases],
        @"
    function f() {
      const o = { k: 1 };
      const p = o;
      o.toString();
      return p.k;
    }
    "
    );
}

#[test]
fn a_tagged_template_is_not_a_plain_call_control() {
    assert_transform!(
        "function f() {\n  const o = { k: 1 };\n  try {\n    o`x`;\n  } catch {}\n  return o.k;\n}",
        [untwist_deobfuscate::object_props::boxed_past_called_aliases],
        @"
    function f() {
      const o = { k: 1 };
      try {
        o`x`;
      } catch {}
      return o.k;
    }
    "
    );
}

#[test]
fn an_optional_call_is_not_a_plain_call_control() {
    assert_transform!(
        "function f() {\n  const o = { k: 1 };\n  try {\n    o?.();\n  } catch {}\n  return o.k;\n}",
        [untwist_deobfuscate::object_props::boxed_past_called_aliases],
        @"
    function f() {
      const o = { k: 1 };
      try {
        o?.();
      } catch {}
      return o.k;
    }
    "
    );
}

#[test]
fn a_write_through_the_alias_counts_control() {
    assert_transform!(
        "function f() {\n  const o = { k: 1 };\n  const p = o;\n  p.k = 2;\n  return p.k + o.k;\n}",
        [untwist_deobfuscate::object_props::boxed_past_called_aliases],
        @"
    function f() {
      const o = { k: 1 };
      const p = o;
      p.k = 2;
      return p.k + o.k;
    }
    "
    );
}

#[test]
fn a_reassigned_object_is_kept_control() {
    assert_transform!(
        "function f() {\n  let o = { k: 1 };\n  const p = o;\n  o = g;\n  new o(3);\n  return p.k + o.k;\n}",
        [untwist_deobfuscate::object_props::boxed_past_called_aliases],
        @"
    function f() {
      let o = { k: 1 };
      const p = o;
      o = g;
      new o(3);
      return p.k + o.k;
    }
    "
    );
}

#[test]
fn a_reassigned_alias_is_kept_control() {
    assert_transform!(
        "function f() {\n  const o = { k: 1 };\n  let p = o;\n  p = g();\n  new o();\n  return p.k;\n}",
        [untwist_deobfuscate::object_props::boxed_past_called_aliases],
        @"
    function f() {
      const o = { k: 1 };
      let p = o;
      p = g();
      new o();
      return p.k;
    }
    "
    );
}

#[test]
fn a_key_the_object_does_not_have_keeps_the_alias_control() {
    assert_transform!(
        "function f() {\n  const o = { k: 1 };\n  const p = o;\n  if (dead()) {\n    new o();\n  }\n  return p.k + p.length;\n}",
        [untwist_deobfuscate::object_props::boxed_past_called_aliases],
        @"
    function f() {
      const o = { k: 1 };
      const p = o;
      if (dead()) {
        new o();
      }
      return p.k + p.length;
    }
    "
    );
}

#[test]
fn an_alias_read_before_it_is_set_is_kept_control() {
    assert_transform!(
        "function f() {\n  if (dead()) {\n    new o();\n  }\n  const a = p.k;\n  var o = { k: 1 };\n  var p = o;\n  return a;\n}",
        [untwist_deobfuscate::object_props::boxed_past_called_aliases],
        @"
    function f() {
      if (dead()) {
        new o();
      }
      const a = p.k;
      var o = { k: 1 };
      var p = o;
      return a;
    }
    "
    );
}

#[test]
fn an_alias_set_before_its_object_is_kept_control() {
    assert_transform!(
        "function f() {\n  var p = o;\n  var o = { k: 1 };\n  if (dead()) {\n    new o();\n  }\n  return p.k;\n}",
        [untwist_deobfuscate::object_props::boxed_past_called_aliases],
        @"
    function f() {
      var p = o;
      var o = { k: 1 };
      if (dead()) {
        new o();
      }
      return p.k;
    }
    "
    );
}

#[test]
fn an_alias_passed_on_is_kept_control() {
    assert_transform!(
        "function f() {\n  const o = { k: 1 };\n  const p = o;\n  new o(3);\n  g(p);\n  return p.k;\n}",
        [untwist_deobfuscate::object_props::boxed_past_called_aliases],
        @"
    function f() {
      const o = { k: 1 };
      const p = o;
      new o(3);
      g(p);
      return p.k;
    }
    "
    );
}
