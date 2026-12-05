use oxc_allocator::Allocator;
use untwist_core::parse::parse_program;
use untwist_unpack::view::{plan, Plan, Shape};

fn planned(source: &str) -> Option<Plan> {
    let alloc = Allocator::default();
    let parsed = parse_program(&alloc, source);
    assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
    plan(&parsed.program)
}

fn ids(plan: &Plan) -> Vec<&str> {
    plan.parts
        .iter()
        .map(|part| part.id.as_deref().unwrap_or("-"))
        .collect()
}

fn texts<'s>(source: &'s str, plan: &Plan) -> Vec<&'s str> {
    plan.parts
        .iter()
        .map(|part| &source[part.start as usize..part.end as usize])
        .collect()
}

const WEBPACK4: &str = "(function (modules) {
  var cache = {};
  function require(id) {
    if (cache[id]) return cache[id].exports;
    var module = cache[id] = { exports: {} };
    modules[id].call(module.exports, module, module.exports, require);
    return module.exports;
  }
  return require(3);
})([
  function (module, exports) {
    exports.a = 1;
  },
  function (module, exports, require) {
    exports.b = require(0).a + 1;
  },
  ,
  function (module, exports, require) {
    console.log(require(1).b);
  }
]);
";

#[test]
fn each_factory_of_an_array_table_is_a_module_with_its_index() {
    let plan = planned(WEBPACK4).expect("a plan");
    assert_eq!(plan.shape, Shape::ModuleTable);
    assert_eq!(ids(&plan), ["0", "1", "3"]);
    assert!(texts(WEBPACK4, &plan)[2]
        .starts_with("function (module, exports, require) {\n    console.log"));
}

#[test]
fn an_object_table_keys_its_modules() {
    let source = "(() => {
  var modules = {
    12: (module, exports) => { exports.a = 1; },
    \"./src/b.js\": (module, exports, require) => { exports.b = require(12).a; },
    34: function (module) { module.exports = 2; }
  };
  var cache = {};
  function require(id) { return cache[id] || (cache[id] = { exports: {} }, modules[id](cache[id], cache[id].exports, require), cache[id]).exports; }
  require(\"./src/b.js\");
})();
";
    let plan = planned(source).expect("a plan");
    assert_eq!(plan.shape, Shape::ModuleTable);
    assert_eq!(ids(&plan), ["12", "./src/b.js", "34"]);
}

#[test]
fn a_browserify_pair_counts_as_a_factory() {
    let source = "(function e(t, n, r) { return t; })({
  1: [function (require, module, exports) { exports.a = require(\"./b\"); }, { \"./b\": 2 }],
  2: [function (require, module, exports) { exports.b = 2; }, {}],
  3: [function (require, module, exports) { require(\"./a\"); }, { \"./a\": 1 }]
}, {}, [3]);
";
    let plan = planned(source).expect("a plan");
    assert_eq!(plan.shape, Shape::ModuleTable);
    assert_eq!(ids(&plan), ["1", "2", "3"]);
}

#[test]
fn a_small_table_inside_a_large_program_is_not_the_module_table() {
    let mut source = String::from("var handlers = [function (a) { return a; }, function (b) { return b; }, function (c) { return c; }];\n");
    for index in 0..40 {
        source.push_str(&format!(
            "function work{index}(value) {{\n  return handlers[{index} % 3](value) + {index};\n}}\n"
        ));
    }
    let plan = planned(&source).expect("a plan");
    assert_eq!(plan.shape, Shape::Statements);
}

#[test]
fn statements_inside_the_main_wrapper_are_the_units() {
    let mut body = String::new();
    for index in 0..3 {
        body.push_str(&format!("  class Big{index} {{\n"));
        for method in 0..45 {
            body.push_str(&format!("    m{method}() {{ return {method}; }}\n"));
        }
        body.push_str("  }\n");
    }
    let source = format!("(function () {{\n  \"use strict\";\n  var a = 1;\n  var b = 2;\n{body}  console.log(a, b, Big0, Big1, Big2);\n}})();\n");
    let plan = planned(&source).expect("a plan");
    assert_eq!(plan.shape, Shape::Statements);
    let names: Vec<_> = plan
        .parts
        .iter()
        .map(|part| part.name.as_deref().unwrap_or("-"))
        .collect();
    assert_eq!(names, ["a", "Big0", "Big1", "Big2", "-"]);
    assert!(texts(&source, &plan)[0].starts_with("var a = 1;\n  var b = 2;"));
}

#[test]
fn a_commonjs_wrapper_is_one_named_unit() {
    let source = "(function () {
  var cjs = {};
  var hasRequiredCjs;
  function requireCjs() {
    if (hasRequiredCjs) return cjs;
    hasRequiredCjs = 1;
    cjs.value = 1;
    return cjs;
  }
  var shout;
  var hasRequiredShout;
  function requireShout() {
    if (hasRequiredShout) return shout;
    hasRequiredShout = 1;
    var cjsValue = requireCjs().value;
    shout = function (text) { return text + cjsValue; };
    return shout;
  }
  console.log(requireShout()(\"x\"));
})();
";
    let plan = planned(source).expect("a plan");
    let groups: Vec<_> = plan
        .parts
        .iter()
        .map(|part| part.group.as_deref().unwrap_or("-"))
        .collect();
    assert_eq!(groups, ["cjs", "shout", "-"]);
}

#[test]
fn library_banners_label_the_unit_they_cover() {
    let source = "(function () {
  // core-js 3.39: internals/a.js
  function a() {
    return 1;
  }
  // core-js 3.39: internals/b.js
  function b() {
    return 2;
  }
  // vars
  function own() {
    return a() + b();
  }
  own();
})();
";
    let plan = planned(source).expect("a plan");
    let first = &plan.parts[0];
    let library = first.library.as_ref().expect("a library");
    assert_eq!(library.package, "core-js");
    assert_eq!(library.range, "3.39");
    assert_eq!(first.matched, 2);
    assert!(texts(source, &plan)[0].starts_with("// core-js 3.39: internals/a.js"));
    assert!(plan.parts[1..].iter().all(|part| part.library.is_none()));
}

#[test]
fn a_program_of_one_statement_has_no_plan() {
    assert!(planned("console.log(1);\n").is_none());
}

#[test]
fn a_chunk_pushed_onto_the_loader_is_a_module_table() {
    let source = "(self.webpackChunk = self.webpackChunk || []).push([[7], {
  101: (module, exports, require) => { exports.a = require(102).b; },
  102: (module, exports) => { exports.b = 1; }
}]);
";
    let plan = planned(source).expect("a plan");
    assert_eq!(plan.shape, Shape::ModuleTable);
    assert_eq!(ids(&plan), ["101", "102"]);
}

#[test]
fn a_table_handed_to_the_main_call_counts_however_small() {
    let source = "(function (modules) {
  var cache = {};
  function load(id) {
    if (cache[id]) return cache[id].exports;
    var module = cache[id] = { exports: {}, id: id, loaded: false, children: [], parents: [] };
    modules[id].call(module.exports, module, module.exports, load);
    module.loaded = true;
    return module.exports;
  }
  load.m = modules;
  load.c = cache;
  return load(0);
})([function (m, e, r) { r(1); }, function (m) { m.exports = 1; }]);
";
    let plan = planned(source).expect("a plan");
    assert_eq!(plan.shape, Shape::ModuleTable);
    assert_eq!(ids(&plan), ["0", "1"]);
}

#[test]
fn a_declared_table_the_runtime_indexes_is_the_module_table() {
    let source = "(() => {
  var modules = {
    1: (module, exports, load) => { load(2).say(\"hi\"); },
    2: (module, exports) => { exports.say = (text) => console.log(text); }
  };
  var cache = {};
  function load(id) {
    var known = cache[id];
    if (known !== undefined) return known.exports;
    var module = cache[id] = { exports: {} };
    modules[id](module, module.exports, load);
    return module.exports;
  }
  load.d = function (exports, definition) { for (var key in definition) Object.defineProperty(exports, key, { enumerable: true, get: definition[key] }); };
  load.o = function (object, key) { return Object.prototype.hasOwnProperty.call(object, key); };
  load.r = function (exports) { Object.defineProperty(exports, \"__esModule\", { value: true }); };
  load(1);
})();
";
    let plan = planned(source).expect("a plan");
    assert_eq!(plan.shape, Shape::ModuleTable);
    assert_eq!(ids(&plan), ["1", "2"]);
}

#[test]
fn an_object_of_methods_nobody_indexes_is_not_a_module_table() {
    let mut source = String::from(
        "var tools = { a: function (x) { return x; }, b: function (y) { return y; } };\n",
    );
    for index in 0..20 {
        source.push_str(&format!(
            "console.log(tools.a({index}), tools.b({index}));\n"
        ));
    }
    let plan = planned(&source).expect("a plan");
    assert_eq!(plan.shape, Shape::Statements);
}

#[test]
fn an_indexed_call_without_a_module_object_is_no_loader() {
    let mut source = String::from("var steps = { a: function (x, y, z) { return x + y + z; }, b: function (x, y, z) { return x * y * z; } };\nfunction run(key, x) { return steps[key](x, x, x); }\n");
    for index in 0..20 {
        source.push_str(&format!(
            "console.log(run(\"a\", {index}), run(\"b\", {index}));\n"
        ));
    }
    let plan = planned(&source).expect("a plan");
    assert_eq!(plan.shape, Shape::Statements);
}

#[test]
fn an_iife_handed_an_array_of_callbacks_is_not_a_module_table() {
    let source = "(function (steps) {
  var out = [];
  for (var i = 0; i < steps.length; i++) out.push(steps[i](i));
  console.log(out.join());
})([
  function (n) { return n + 1; },
  function (n) { return n * 2; },
  function (n) { return \"s\" + n; }
]);
";
    assert!(planned(source).is_none_or(|plan| plan.shape == Shape::Statements));
}

#[test]
fn handlers_called_by_name_are_not_a_module_table() {
    let source = "var handlers = {
  open: function (module, exports) { exports.x = 1; },
  close: function (module, exports) { exports.y = 2; }
};
var m = { exports: {} };
handlers.open(m, m.exports);
handlers.close(m, m.exports);
console.log(m.exports.x + m.exports.y);
";
    let plan = planned(source).expect("a plan");
    assert_eq!(plan.shape, Shape::Statements);
}
