use untwist_core::pass::Note;
use untwist_core::semantic::{assume_shared_globals, SharedGlobals};
use untwist_deobfuscate::notes;

const HEAD: &str = "function __STRING_ARRAY__() {\n  var h = ['log'];\n  __STRING_ARRAY__ = function () { return h; };\n  return __STRING_ARRAY__();\n}\nfunction __DECODE_0__(a, b) {\n  a = a - 0;\n  var e = __STRING_ARRAY__();\n  return e[a];\n}\n";

const WRAPPED_UNIT: &str = "\
function a() { var h = ['log', 'Hello World!']; a = function () { return h; }; return a(); }
function b(c, d) { var e = a(); b = function (f, g) { f = f - 0x0; return e[f]; }; return b(c, d); }
console[b(0x0)](b(0x1));";

const ROTATED_UNIT: &str = "\
function __STRING_ARRAY__() { var h = ['log', 'Hello World!']; __STRING_ARRAY__ = function () { return h; }; return __STRING_ARRAY__(); }
function __DECODE_0__(c, d) { var e = __STRING_ARRAY__(); __DECODE_0__ = function (f, g) { f = f - 0x0; return e[f]; }; return __DECODE_0__(c, d); }
(function (c, d) {
  var k = __DECODE_0__, f = c();
  while (!![]) {
    try {
      var g = parseInt(k(0x0)) / 0x1;
      if (g === d) break;
      else f['push'](f['shift']());
    } catch (h) { f['push'](f['shift']()); }
  }
})(__STRING_ARRAY__, 0x6);
console[__DECODE_0__(0x0)](__DECODE_0__(0x1));";

const A_DECODER_THAT_BAILS: &str = "\
function a() { var h = ['log']; a = function () { return h; }; return a(); }
function b(c, d) { var e = a(); b = function (f, g) { f = f - 0x0; return e[f] + 1n; }; return b(c, d); }
console.log(b(0x0));";

const A_DECODER_THAT_SPENDS_THE_HEAP_BUDGET: &str = "\
function a() { var h = ['x']; a = function () { return h; }; return a(); }
function b(c, d) { var e = a(); b = function (f, g) { f = f - 0x0; var t = e[f]['repeat'](4096)['repeat'](4096), u = t['repeat'](1); return u['length'] > 0 ? e[f] : t; }; return b(c, d); }
console.log(b(0x0));";

const SPINNING_UNIT_FUEL: u64 = 1_000_000;
const ENDLESS_UNITS: usize = 5;
const SPINNING_UNITS: usize = 40;

fn spinning_units() -> String {
    (0..SPINNING_UNITS)
        .map(|unit| {
            format!(
                "function a{unit}() {{ var h = ['x{unit}']; a{unit} = function () {{ return h; }}; return a{unit}(); }}\n\
                 function b{unit}(c, d) {{ var e = a{unit}(); b{unit} = function (f, g) {{ f = f - 0x0; var t = 0; \
                 for (var i = 0; i < 99999; i++) {{ for (var j = 0; j < 99999; j++) {{ t = t + 1 - 1; }} }} \
                 return e[f]; }}; return b{unit}(c, d); }}\nconsole.log(b{unit}(0x0));\n"
            )
        })
        .collect()
}

fn rotators_that_never_end() -> String {
    (0..ENDLESS_UNITS)
        .map(|unit| {
            format!(
                "function a{unit}() {{ var h = ['2x', '8y', 'zz']; a{unit} = function () {{ return h; }}; return a{unit}(); }}\n\
                 function b{unit}(c, d) {{ c = c - 0; var e = a{unit}(); return e[c]; }}\n\
                 (function (c, d) {{ var k = b{unit}, f = c(); while (!![]) {{ try {{ if (parseInt(k(0)) / 1 + parseInt(k(1)) / 2 === d) break; \
                 else f['push'](f['shift']()); }} catch (h) {{ f['push'](f['shift']()); }} }} }})(a{unit}, 7);\n"
            )
        })
        .collect()
}

fn a_points_to_budget_gadget() -> String {
    let objects = vec!["{}"; 600].join(",");
    format!(
        "(function () {{\n\
         function a() {{ var h = ['log', 'hello']; a = function () {{ return h; }}; return a(); }}\n\
         function b(c, d) {{ var e = a(); b = function (f, g) {{ f = f - 0x0; return e[f].slice(0); }}; return b(c, d); }}\n\
         var q = [{objects}];\n\
         for (var i = 0; i < q.length; i++) for (var n = 0; n < q.length; n++) q[i][n] = q[n];\n\
         console.log(b(0x0), b(0x1));\n\
         }})();"
    )
}

fn a_deep_control_flow_nest() -> String {
    format!(
        "var o = {{ abcde: function (a, b) {{ return a + b; }} }};\nx = {}1{};\n",
        "o.abcde(".repeat(300),
        ", 1)".repeat(300)
    )
}

const A_MUTATING_DECODER: &str = "\
function __STRING_ARRAY__() { var h = ['log']; __STRING_ARRAY__ = function () { return h; }; return __STRING_ARRAY__(); }
function __DECODE_0__(c, d) { var e = __STRING_ARRAY__(); __DECODE_0__ = function (f, g) { f = f - 0x0; e[0] = 'mutated'; return e[f]; }; return __DECODE_0__(c, d); }
console.log(__DECODE_0__(0x0));";

const A_DECODER_READING_OUTER_STATE: &str = "\
function __STRING_ARRAY__() { var h = ['log']; __STRING_ARRAY__ = function () { return h; }; return __STRING_ARRAY__(); }
var n = 0;
function __DECODE_0__(c) { var e = __STRING_ARRAY__(); n++; return e[c]; }
console.log(__DECODE_0__(0x0));";

const A_BUILT_IN_REPLACED: &str = "\
function __STRING_ARRAY__() { var h = [72, 105]; __STRING_ARRAY__ = function () { return h; }; return __STRING_ARRAY__(); }
function __DECODE_0__(c) { var e = __STRING_ARRAY__(); return String.fromCharCode(e[c]); }
String.fromCharCode = function () { return 'X'; };
console.log(__DECODE_0__(0x0));";

const TWO_REFUSED_UNITS_WHOSE_ORIGINAL_NAMES_COLLIDE: &str = "\
(function () {
  function a() { var h = ['z']; a = function () { return h; }; return a(); }
  function b(c, d) { var e = a(); b = function (f, g) { f = f - 0x0; return e[f] + 1n; }; return b(c, d); }
  console.log(b(0x0));
  (function () {
    function a() { var h = ['z']; a = function () { return h; }; return a(); }
    function b(c, d) { var e = a(); b = function (f, g) { f = f - 0x0; return e[f] + 1n; }; return b(c, d); }
    console.log(b(0x0));
  })();
})();";

const AN_OUT_OF_RANGE_INDEX: &str = "\
function a() { var h = ['log']; a = function () { return h; }; return a(); }
function b(c, d) { var e = a(); b = function (f, g) { f = f - 0x0; return e[f]; }; return b(c, d); }
console.log(b(0x1f4));";

const AN_UNDECODABLE_CALL: &str = "\
function a() { var h = ['log']; a = function () { return h; }; return a(); }
function b(c, d) { var e = a(); b = function (f, g) { f = f - 0x0; return e[f]; }; return b(c, d); }
console.log(b(unknownGlobal));";

const A_UNIT_REACHED_THROUGH_THE_GLOBAL_OBJECT: &str = "\
function a() { var h = ['log']; a = function () { return h; }; return a(); }
function b(c, d) { var e = a(); b = function (f, g) { f = f - 0x0; return e[f]; }; return b(c, d); }
this[String.fromCharCode(97)]().reverse();
console.log(b(0));";

const A_BOOTSTRAP_WHOSE_TABLE_IS_WRITTEN: &str = "\
function a() { var h = ['log']; a = function () { return h; }; return a(); }
function b(c, d) { var e = a(); b = function (f, g) { f = f - 0x0; return e[f]; }; return b(c, d); }
!(function (e) {
  function n(t) { var m = { exports: {} }; return e[t].call(m.exports, m, m.exports, n), m.exports; }
  e[0] = function (x, y, z) { console.log(b(0)); };
  n.d = function (t, k, g) { Object.defineProperty(t, k, { value: g }); };
  return n(0);
})([function (x, y, z) { z.d(y, 'v', 1); }]);";

const A_UNIT_WHOSE_GLOBAL_NAMES_ARE_LISTED: &str = "\
function a() { var h = ['log']; a = function () { return h; }; return a(); }
function b(c, d) { var e = a(); b = function (f, g) { f = f - 0x0; return e[f]; }; return b(c, d); }
console.log(b(0), Object.keys(this).length);";

const A_GLOBAL_HANDED_TO_A_REQUIRED_PATH: &str = "\
function a() { var h = ['log', 'node:path']; a = function () { return h; }; return a(); }
function b(c, d) { var e = a(); b = function (f, g) { f = f - 0x0; return e[f]; }; return b(c, d); }
var path = require(b(1));
try { path.basename(this); } catch (error) { console.log(b(0)); }";

const AN_ARRAY_OF_ARRAYS: &str = "\
function __STRING_ARRAY__() { var h = [['x']]; __STRING_ARRAY__ = function () { return h; }; return __STRING_ARRAY__(); }
function __DECODE_0__(c, d) { var e = __STRING_ARRAY__(); return e[c]; }
console.log(__DECODE_0__(0));";

const AN_ARRAY_WITHOUT_A_DECODER: &str = "\
function __STRING_ARRAY__() { var h = ['log']; __STRING_ARRAY__ = function () { return h; }; return __STRING_ARRAY__(); }
console.log(__STRING_ARRAY__());";

const AN_UNATTRIBUTED_DECODER: &str = "\
function __DECODE_0__(x) { return 'ZZZ'; }
function a1() { var h = ['log', 'first']; a1 = function () { return h; }; return a1(); }
function b1(c, d) { var e = a1(); b1 = function (f, g) { f = f - 0x0; return e[f]; }; return b1(c, d); }
console[b1(0x0)](b1(0x1));
console.log(__DECODE_0__(0x0));";

const A_LABELLED_DECODER: &str = "\
function __STRING_ARRAY__() { var h = ['log']; __STRING_ARRAY__ = function () { return h; }; return __STRING_ARRAY__(); }
l: function __DECODE_0__(c, d) { var e = __STRING_ARRAY__(); return e[c]; }
console[__DECODE_0__(0)]();";

const AN_UNCALLED_DECODER_WITH_AN_EFFECT: &str = "\
function a() { var h = ['2x', '8y', 'zz']; a = function () { return h; }; return a(); }
function b(c, d) { console.log(c); c = c - 0; var e = a(); return e[c]; }
(function (c, d) { var k = b, f = c(); while (!![]) { try { if (parseInt(k(0)) / 1 + parseInt(k(1)) / 2 === d) break; else f['push'](f['shift']()); } catch (h) { f['push'](f['shift']()); } } })(a, 6);";

const A_DECODER_WHOSE_REGEXP_IS_READ_LATER: &str = "\
function a() { var h = ['2x', '8y', 'zz']; a = function () { return h; }; return a(); }
function b(c, d) { c = c - 0; var e = a(); return e[c].replace(/(z)$/, '$1'); }
(function (c, d) { var k = b, f = c(); while (!![]) { try { if (parseInt(k(0)) / 1 + parseInt(k(1)) / 2 === d) break; else f['push'](f['shift']()); } catch (h) { f['push'](f['shift']()); } } })(a, 6);
console.log(b(2), RegExp.$1);";

const A_CONTROL_FLOW_OBJECT_MISSING_A_KEY: &str =
    "function hi() {\n  var obj = { rLxJs: '6|0|4' };\n  console.log(obj.rLxJs, obj.zzzzz);\n}";

const A_DISPATCH_OBJECT_WRITTEN_OUTSIDE_ITS_DEAD_BRANCH: &str = "function hi() {\n  var obj = { rLxJs: '6|0|4', aokfw: function (a, b) { return a === b; } };\n  if (obj.aokfw('aa', 'bb')) {\n    obj = { rLxJs: 'x' };\n  }\n  sink(obj);\n  console.log(obj.rLxJs);\n}";

const A_DEAD_WRITE_INSIDE_A_LIVE_STATEMENT: &str = "function hi() {\n  var obj = { rLxJs: '6|0|4', aokfw: function (a, b) { return a === b; } };\n  obj.aokfw('aa', 'bb') ? obj = { rLxJs: 'x' } : 0;\n  console.log(obj.rLxJs);\n}";

const A_LOGICAL_FORWARDER_GIVEN_AN_UNRESOLVED_ARGUMENT: &str = "function hi() {\n  var obj = { aokfw: function (a, b) { return a || b; } };\n  console.log(obj.aokfw(p, q));\n}";

const A_SELF_DEFENDING_CONTROLLER_THAT_ESCAPES: &str = "var e = (function () {\n  var f = !![];\n  return function (g, h) {\n    var i = f ? function () {\n      if (h) {\n        var j = h['apply'](g, arguments);\n        h = null;\n        return j;\n      }\n    } : function () {};\n    f = ![];\n    return i;\n  };\n})();\nconsole.log(typeof e);";

const A_SELF_DEFENDING_CALLBACK_WITH_A_PATCHED_BUILT_IN: &str = "String.prototype.search = function () { return 0; };\nvar c = (function () {\n  var o = true;\n  return function (n, t) {\n    var e = o ? function () {\n      if (t) {\n        var r = t.apply(n, arguments);\n        t = null;\n        return r;\n      }\n    } : function () {};\n    o = false;\n    return e;\n  };\n})();\nvar s = c(this, function () {\n  return s.toString().search(\"(((.+)+)+)+$\").toString().constructor(s).search(\"(((.+)+)+)+$\");\n});\ns();\nconsole.log(1);";

const LAYERED_CONSOLE_SILENCING: &str =
    include_str!("../../../untwist/tests/data/protection_layers/console-timing.js");
const A_DOMAIN_LOCK: &str = include_str!("../../../untwist/tests/data/protection_layers/lock.js");
const A_TIMED_DEBUG_PROTECTION_BESIDE_A_CONTROLLER: &str = "function dpf(ret) {\n  function debuggerProtection(counter) {\n    if (typeof counter === \"string\") {\n      return function (arg) {}.constructor(\"while (true) {}\").apply(\"counter\");\n    } else if ((\"\" + counter / counter).length !== 1 || counter % 20 === 0) {\n      (function () {\n        return true;\n      }).constructor(\"debugger\").call(\"action\");\n    } else {\n      (function () {\n        return false;\n      }).constructor(\"debugger\").apply(\"stateObject\");\n    }\n    debuggerProtection(++counter);\n  }\n  try {\n    if (ret) {\n      return debuggerProtection;\n    } else {\n      debuggerProtection(0);\n    }\n  } catch (y) {}\n}\nsetInterval(dpf, 4000);\nvar e = (function () {\n  var f = !![];\n  return function (g, h) {\n    var i = f ? function () {\n      if (h) {\n        var j = h['apply'](g, arguments);\n        h = null;\n        return j;\n      }\n    } : function () {};\n    f = ![];\n    return i;\n  };\n})();\nconsole.log(typeof e);";
const A_DEBUG_PROTECTION_THAT_ESCAPES: &str = "function dpf(ret) {\n  function debuggerProtection(counter) {\n    if (typeof counter === \"string\") {\n      return function (arg) {}.constructor(\"while (true) {}\").apply(\"counter\");\n    } else if ((\"\" + counter / counter).length !== 1 || counter % 20 === 0) {\n      (function () {\n        return true;\n      }).constructor(\"debugger\").call(\"action\");\n    } else {\n      (function () {\n        return false;\n      }).constructor(\"debugger\").apply(\"stateObject\");\n    }\n    debuggerProtection(++counter);\n  }\n  try {\n    if (ret) {\n      return debuggerProtection;\n    } else {\n      debuggerProtection(0);\n    }\n  } catch (y) {}\n}\nconsole.log(typeof dpf);";

const A_TIMED_DEBUG_PROTECTION_THAT_ESCAPES: &str = "function dpf(ret) {\n  function debuggerProtection(counter) {\n    if (typeof counter === \"string\") {\n      return function (arg) {}.constructor(\"while (true) {}\").apply(\"counter\");\n    } else if ((\"\" + counter / counter).length !== 1 || counter % 20 === 0) {\n      (function () {\n        return true;\n      }).constructor(\"debugger\").call(\"action\");\n    } else {\n      (function () {\n        return false;\n      }).constructor(\"debugger\").apply(\"stateObject\");\n    }\n    debuggerProtection(++counter);\n  }\n  try {\n    if (ret) {\n      return debuggerProtection;\n    } else {\n      debuggerProtection(0);\n    }\n  } catch (y) {}\n}\nsetInterval(dpf, 4000);\nconsole.log(typeof dpf);";

const A_SELF_DEFENDING_CONTROLLER_A_GLOBAL_MAY_LIST: &str = "console.log(Object.keys(globalThis).length);\nvar c = (function () {\n  var o = true;\n  return function (n, t) {\n    var e = o ? function () {\n      if (t) {\n        var r = t.apply(n, arguments);\n        t = null;\n        return r;\n      }\n    } : function () {};\n    o = false;\n    return e;\n  };\n})();\nvar s = c(this, function () {\n  return s.toString().search(\"(((.+)+)+)+$\").toString().constructor(s).search(\"(((.+)+)+)+$\");\n});\ns();";

const A_DEBUG_PROTECTION_A_GLOBAL_MAY_LIST: &str = "console.log(Object.keys(globalThis).length);\nsetInterval(dpf, 4000);\nfunction dpf(ret) {\n  function debuggerProtection(counter) {\n    if (typeof counter === \"string\") {\n      return function (arg) {}.constructor(\"while (true) {}\").apply(\"counter\");\n    } else if ((\"\" + counter / counter).length !== 1 || counter % 20 === 0) {\n      (function () {\n        return true;\n      }).constructor(\"debugger\").call(\"action\");\n    } else {\n      (function () {\n        return false;\n      }).constructor(\"debugger\").apply(\"stateObject\");\n    }\n    debuggerProtection(++counter);\n  }\n  try {\n    if (ret) {\n      return debuggerProtection;\n    } else {\n      debuggerProtection(0);\n    }\n  } catch (y) {}\n}";

macro_rules! behaviour_unit {
    ($line:literal) => {
        concat!(
            "function a() { var h = ['log', 'deobfuscate', 'console', 'Hello World!']; a = function () { return h; }; return a(); }\n",
            "function b(c, d) {\nvar e = a();\nreturn (b = function (f, g) {\nf = f - 0;\nvar i = e[f];\nreturn i;\n}), b(c, d);\n}\n",
            $line,
            "\nconsole.log(b(0));\nconsole.log(b(1));\nconsole.log(b(2));\nconsole.log(b(3));\n"
        )
    };
}

const A_STRING_ARRAY_THAT_ESCAPES: &str =
    include_str!("../../../../fixtures/behaviour/string-array-escapes.js");

const A_DECODER_USED_AS_A_VALUE: &str = behaviour_unit!("[1].map(b);");

const A_DECODER_USED_AS_A_VALUE_IN_A_LIVE_GUARDED_BRANCH: &str =
    behaviour_unit!("if (b(0) === 'log') { [1].map(b); }");

const A_WITH_STATEMENT: &str = behaviour_unit!("with ({}) {}");

const A_DIRECT_EVAL: &str = behaviour_unit!("eval('1');");

const A_UNIT_IN_A_BLOCK_CALLED_OUTSIDE_IT: &str =
    "{ function a() { var h = ['s0', 's1', 's2']; a = function () { return h; }; return a(); }
function b(i) { var e = a(); return e[i]; } }
console.log(b(0), b(1), typeof a);";

const A_ROTATOR_IN_AN_UNCALLED_FUNCTION: &str =
    include_str!("../../../../fixtures/behaviour/06-rotator-in-uncalled-function.js");

const A_CALL_BEFORE_THE_ROTATOR: &str =
    include_str!("../../../../fixtures/behaviour/08-call-before-rotator.js");

const A_DECODER_BOUND_AFTER_THE_ROTATOR: &str =
    include_str!("../../../../fixtures/behaviour/var-decoder-declared-after-rotator.js");

const A_SECOND_DECODER_BOUND_AFTER_THE_ROTATOR: &str = "function a() { var h = ['p', 'q', 'log']; a = function () { return h; }; return a(); }\nfunction b(c, d) { var e = a(); c = c - 0; return e[c]; }\n(function (c, d) { var e = c(); var t = 0; while (!![]) { try { if (b(0) === 'log') break; else e['push'](e['shift']()); } catch (h) { e['push'](e['shift']()); } if (t++ > 5) break; } })(a, 0);\nvar g = function (c, d) { var e = a(); c = c - 0; return e[c]; };\nconsole.log(b(0), g(1), g(2));";

const A_REASSIGNED_CONST_DECODER: &str = "function a() { var h = ['p', 'q']; a = function () { return h; }; return a(); }\nconst b = function (c, d) { var e = a(); b = function (f) { return e[f - 0]; }; return b(c, d); };\nconsole.log(b(0), b(1));";

const A_ROTATOR_THAT_DEFINES_A_GLOBAL: &str =
    include_str!("../../../../fixtures/behaviour/13-rotator-defines-global.js");

const A_ROTATOR_THAT_HOLDS_A_CALL_CONTROLLER: &str = r#"
function a() { var h = ['log', 'Hello World!', 'init']; a = function () { return h; }; return a(); }
function b(c, d) { c = c - 0; var e = a(); return e[c]; }
(function (c, d) {
  const x = (function () { let X = !![]; return function (u, z) { const O = X ? function () { if (z) { const L = z['apply'](u, arguments); z = null; return L; } } : function () {}; X = ![]; return O; }; }());
  (function () { x(this, function () { const t = new RegExp('function *\\( *\\)'); const z = g('init'); if (!t['test'](z + 'chain')) { z('0'); } else { g(); } })(); }());
  var e = c();
  while (!![]) { try { if (b(1) === d) break; else e['push'](e['shift']()); } catch (h) { e['push'](e['shift']()); } }
})(a, 'Hello World!');
function g(f) { function s(x) { if (typeof x === 'string') { return function () {}; } s(++x); } try { if (f) { return s; } else { s(0); } } catch (x) {} }
console[b(0)](b(1));
"#;

const A_NAME_SPELLED_IN_A_STRING: &str =
    include_str!("../../../../fixtures/behaviour/04-eval-names-array.js");

const A_DECODER_REASSIGNED: &str =
    include_str!("../../../../fixtures/behaviour/24-decoder-reassigned.js");

const AN_ARRAY_DECLARED_TWICE: &str =
    include_str!("../../../../fixtures/behaviour/redeclare-array.js");

const AN_ARRAY_NAME_DECLARED_IN_A_BLOCK: &str =
    include_str!("../../../../fixtures/behaviour/block-fn-array.js");

const AN_ARRAY_READING_A_DECLARED_UNDEFINED: &str = "(function(undefined){\nfunction qa(){ var h=['s0',undefined,'s2']; qa=function(){return h;}; return qa(); }\nfunction qb(i){ var e=qa(); return e[i] + '|'; }\nconsole.log(qb(0)); console.log(qb(1));\n})('X');";

const A_PLAIN_ARRAY_READ_THROUGH_THE_GLOBAL_OBJECT: &str = "var qa = ['s0', 's1'];\nvar qb = function (i) { var e = qa[i -= 0]; return e; };\nconsole.log(qb('0x0'), globalThis[['q', 'a'].join('')]);";

const A_PLAIN_ARRAY_READ_BY_A_DECODER: &str = "var qa = ['s0', 's1'];\nfunction qb(i) { var e = qa[i -= 0]; return e; }\nconsole.log(qb('0x0'));";

const A_PLAIN_ARRAY_READ_BY_A_DECODER_CALLED_FIRST: &str = "console.log(1);\nvar qa = ['s0', 's1'];\nfunction qb(i) { var e = qa[i -= 0]; return e; }\nconsole.log(qb('0x0'));";

const A_BUILT_IN_REPLACED_THROUGH_AN_ALIAS: &str = "var P = Array.prototype;\nvar s = P.shift;\nP.shift = function () { return s.call(this); };\n(function () {\n  var qa = ['s0', 's1'];\n  !function (p, q) { !function (r) { for (; --r;) p.push(p.shift()); }(++q); }(qa, 1);\n  var qb = function (i) { var e = qa[i -= 0]; return e; };\n  console.log(qb('0x0'));\n})();";
const A_PLAIN_ARRAY_ROTATED_AFTER_CODE: &str = "console.log(1);\nvar qa = ['s0', 's1'];\n!function (p, q) { !function (r) { for (; --r;) p.push(p.shift()); }(++q); }(qa, 1);\nvar qb = function (i) { var e = qa[i -= 0]; return e; };\nconsole.log(qb('0x0'));";

const A_WRAPPER_WITH_A_REPEATED_PARAMETER: &str = "\
function a() { var h = ['log', 'Hello World!']; a = function () { return h; }; return a(); }
function b(c, d) { var e = a(); b = function (f, g) { f = f - 0x0; return e[f]; }; return b(c, d); }
function w(p, p) { return b(p - 0x0, p); }
console[w(0x0)](w(0x1));";

const AN_INPUT_DECLARING_THE_RESERVED_NAMES: &str = "\
function __STRING_ARRAY__() { var h = ['log', 'Hello World!']; __STRING_ARRAY__ = function () { return h; }; return __STRING_ARRAY__(); }
function __DECODE_0__(c, d) { var e = __STRING_ARRAY__(); __DECODE_0__ = function (f, g) { f = f - 0x0; return e[f]; }; return __DECODE_0__(c, d); }
console[__DECODE_0__(0x0)](__DECODE_0__(0x1));";

const REACHABILITY_BUDGET: usize = 4096;

fn a_reachability_chain_past_the_budget() -> String {
    let links = REACHABILITY_BUDGET + 1;
    let mut body = String::from("var f0 = function () { return m.alpha; };\n");
    for index in 1..links {
        let previous = index - 1;
        body.push_str(&format!(
            "var f{index} = function () {{ return f{previous}(); }};\n"
        ));
    }
    let last = links - 1;
    body.push_str(&format!(
        "side();\nvar m = {{ alpha: 'x' }};\nreturn f{last}();\n"
    ));
    format!("function outer() {{\n{body}}}\nouter();\n")
}

const A_SELF_DEFENDING_CONTROLLER_THAT_BLOCKS_A_HOIST: &str = "var g = \"outer\";\n(function () { { const g = (function () { let a = true; return function (b, c) { const d = a ? function () { if (c) { const e = c.apply(b, arguments); c = null; return e; } } : function () {}; a = false; return d; }; })(); const h = g(this, function () { return h.toString().search('(((.+)+)+)+$').toString().constructor(h).search('(((.+)+)+)+$'); }); h(); { function g() {} } } log(typeof g); })();";

pub enum Source {
    Whole(&'static str),
    Headed(&'static str),
    Built(fn() -> String),
    Fueled(fn() -> String),
    PointsTo(fn() -> String),
    Superset(&'static str),
    DefaultLane(&'static str),
    WholeRerun(&'static str),
    RegexpRerun(&'static str),
    SharedName(&'static str, &'static str),
}

pub enum Match {
    Contains,
    Exact,
}

pub struct Case {
    pub source: Source,
    pub expects: &'static str,
    pub mode: Match,
}

pub fn program(source: &Source) -> String {
    match source {
        Source::Whole(text)
        | Source::Superset(text)
        | Source::DefaultLane(text)
        | Source::WholeRerun(text)
        | Source::RegexpRerun(text)
        | Source::SharedName(text, _) => (*text).to_string(),
        Source::Headed(body) => format!("{HEAD}{body}"),
        Source::Built(build) | Source::Fueled(build) | Source::PointsTo(build) => build(),
    }
}

pub fn stage_notes(case: &Case, source: &str) -> (String, Vec<Note>) {
    match case.source {
        Source::Superset(_) => crate::common::run_all_stage_notes_extended(source),
        Source::DefaultLane(_) => crate::common::run_all_stage_notes_default_lane(source),
        Source::WholeRerun(_) => {
            let _whole = untwist_deobfuscate::self_defending::PartialRemovalsForbidden::enter();
            crate::common::run_all_stage_notes_default_lane(source)
        }
        Source::RegexpRerun(_) => {
            let _kept = untwist_deobfuscate::watched_units::Forbidden::enter(
                untwist_deobfuscate::watched_units::Watched::Regexp,
            );
            crate::common::run_all_stage_notes(source)
        }
        Source::Fueled(_) => crate::common::run_all_stage_notes_fueled(source, SPINNING_UNIT_FUEL),
        Source::PointsTo(_) => crate::common::run_all_stage_notes_points_to(source),
        Source::SharedName(_, name) => {
            let shared = SharedGlobals {
                names: std::iter::once(name.to_string()).collect(),
                ..SharedGlobals::default()
            };
            let _shared = assume_shared_globals(Some(shared));
            crate::common::run_all_stage_notes(source)
        }
        _ => crate::common::run_all_stage_notes(source),
    }
}

pub fn stages(case: &Case, source: &str) -> (String, Vec<String>) {
    let (code, notes) = stage_notes(case, source);
    (code, notes.into_iter().map(|note| note.message).collect())
}

pub const CASES: &[Case] = &[
    Case {
        source: Source::Whole(WRAPPED_UNIT),
        expects: notes::STRING_ARRAY_FOUND,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole(WRAPPED_UNIT),
        expects: notes::ROTATOR_NONE,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole(WRAPPED_UNIT),
        expects: notes::DECODERS_FOUND,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole(ROTATED_UNIT),
        expects: notes::ROTATOR_FOUND,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole("var s = ['a'];\nconsole.log(s[5]);"),
        expects: notes::SIMPLE_ARRAY_ACCESS,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole(
            "(function(undefined){ var s = ['a', undefined];\nconsole.log(s[0] + s[1]); })('b');",
        ),
        expects: notes::SIMPLE_ARRAY_UNDEFINED_NOT_GLOBAL,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole("var s = ['a', 'b'];\ntry { s[0](); } catch (e) { console.log(s[1]); }"),
        expects: notes::SIMPLE_ARRAY_READ_NOT_A_VALUE,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole("function f() { return s[0]; }\nf();\nvar s = ['a'];"),
        expects: notes::ARRAY_READ_BEFORE_DECLARATION,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole(
            "function f() { var s = ['a', 'b']; eval('s.reverse()'); console.log(s[0]); }\nf();",
        ),
        expects: notes::SIMPLE_ARRAY_DIRECT_EVAL,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole(
            "function f() { var s = ['a', 'b']; with ({}) { console.log(s[0]); } }\nf();",
        ),
        expects: notes::SIMPLE_ARRAY_WITH,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole("var s = ['a', 'b'];\nthis.s.reverse();\nconsole.log(s[0]);"),
        expects: notes::SIMPLE_ARRAY_GLOBAL_REACH,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole("var s = ['a', 'b'];\nconsole.log('s' in this, s[0]);"),
        expects: notes::SIMPLE_ARRAY_NAME_OBSERVED,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole(
            "function f() {\n  var s = ['a', 'b'];\n  {\n    function s() {}\n  }\n  console.log(s[0]);\n}\nf();",
        ),
        expects: notes::BLOCK_FUNCTION_NAME,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole(
            "var s = ['a', 'b'];\nvar t = s;\nconsole.log('t' in this, t[0]);",
        ),
        expects: notes::ARRAY_ALIAS_NAME_OBSERVED,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole(
            "function g() { return b[0]; }\nconsole.log(g());\nvar a = ['log'];\nvar b = a;",
        ),
        expects: notes::ARRAY_ALIAS_READ_BEFORE_DECLARATION,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole(
            "var a = ['log'];\nvar b = a;\nconsole[b[0]]();\nfunction f() {\n  var a = 1;\n  return b[0] + a;\n}",
        ),
        expects: notes::ARRAY_ALIAS_NAME_NOT_UNIQUE,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole("var a = ['log'];\nvar b = a;\nfn(b);\nconsole[b[0]]();"),
        expects: notes::ARRAY_ALIAS_ESCAPES,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole(A_CONTROL_FLOW_OBJECT_MISSING_A_KEY),
        expects: notes::OBJECT_MISSING_PROP,
        mode: Match::Contains,
    },
    Case {
        source: Source::Headed("console.log(({ aaa: f(), aaa: 2 }).aaa, __DECODE_0__(0));"),
        expects: notes::OBJECT_AMBIGUOUS_KEY,
        mode: Match::Contains,
    },
    Case {
        source: Source::Headed(
            "function f() { return o.x; }\nf();\nvar o = { x: 1 };\nconsole.log(o.x, __DECODE_0__(0));",
        ),
        expects: notes::OBJECT_READ_BEFORE_DECLARATION,
        mode: Match::Contains,
    },
    Case {
        source: Source::Headed("var alias = __DECODE_0__;\nvar alias = __DECODE_0__;\nalias(0);"),
        expects: notes::WRAPPER_ALIAS_NOT_REMOVABLE,
        mode: Match::Contains,
    },
    Case {
        source: Source::Headed("var alias = __DECODE_0__;\nalias = q;\nalias(0);"),
        expects: notes::WRAPPER_ALIAS_NOT_CONSTANT,
        mode: Match::Contains,
    },
    Case {
        source: Source::Headed("var alias = 1;\nalias = __DECODE_0__;\nalias(0);"),
        expects: notes::WRAPPER_ALIAS_ALREADY_INITIALISED,
        mode: Match::Contains,
    },
    Case {
        source: Source::Headed("var alias;\nalias = __DECODE_0__;\nalias = q;\nalias(0);"),
        expects: notes::WRAPPER_ALIAS_EXTRA_WRITES,
        mode: Match::Contains,
    },
    Case {
        source: Source::Headed(
            "function g() { return alias(0x0, 0x1); }\nconsole[g()]('t');\nvar alias = __DECODE_0__;",
        ),
        expects: notes::WRAPPER_ALIAS_READ_BEFORE_THE_ALIAS,
        mode: Match::Contains,
    },
    Case {
        source: Source::Headed(
            "var alias;\nalias = __DECODE_0__;\nf(alias = alias);\nconsole[alias(0)]();",
        ),
        expects: notes::WRAPPER_ALIAS_SELF_ASSIGNMENT,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole(
            "function c() {\n  var o = ['a', 'b'];\n  c = function () { return o; };\n  return c();\n}\nfunction d(a, b) {\n  var e = c();\n  return (d = function (f, g) { return e[f - 0x10]; }), d(a, b);\n}\nvar z = d;\nconsole.log(z(0x10), z === d);",
        ),
        expects: notes::WRAPPER_ALIAS_LAZY_DECODER,
        mode: Match::Contains,
    },
    Case {
        source: Source::Headed(
            "var alias = __DECODE_0__;\nglobalThis.alias = function () { return 'x'; };\nconsole[alias(0)]();",
        ),
        expects: notes::WRAPPER_ALIAS_GLOBAL_REACH,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole(
            "var A = { k: b }; function a() { const j = ['1', '3', 'hi', 'there', 'x']; a = function () { return j; }; return a(); } function b(c, e) { const f = a(); const s = this && this.k ? '!' : ''; return b = function (g, h) { g = g - 0x0; let i = f[g]; return i + s; }, b(c, e); } (function (c, e) { const f = b, g = c(); while (!![]) { try { const h = parseInt(f(0x0)); if (h === e) break; else g['push'](g['shift']()); } catch (i) { g['push'](g['shift']()); } } }(a, 0x3)); console.log(A.k(0x2), b(0x3));",
        ),
        expects: notes::WRAPPER_OBJECT_ALIAS_THIS,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole(
            "var A = { k: b }; function a() { const j = ['1', '3', 'hi', 'there', 'x']; a = function () { return j; }; return a(); } function b(c, e) { const f = a(); return b = function (g, h) { g = g - 0x0; let i = f[g]; return i; }, b(c, e); } (function (c, e) { const f = A.k, g = c(); while (!![]) { try { const h = parseInt(f(0x0)); if (h === e) break; else g['push'](g['shift']()); } catch (i) { g['push'](g['shift']()); } } }(a, 0x3)); console.log(Object.keys(A).length, A.k(0x2));",
        ),
        expects: notes::WRAPPER_OBJECT_ALIAS_OTHER_USE,
        mode: Match::Contains,
    },
    Case {
        source: Source::Headed(
            "function alias(a, b) { return __DECODE_0__(a - 1, b); }\nf(alias(alias(g(), 3), 4));",
        ),
        expects: notes::WRAPPER_SITE_KEPT,
        mode: Match::Exact,
    },
    Case {
        source: Source::Headed(
            "function alias(a, b) { return __DECODE_0__(a - 1, b); }\nf(alias(alias(g(), 3), 4));",
        ),
        expects: notes::WRAPPER_DEFERRED,
        mode: Match::Contains,
    },
    Case {
        source: Source::Headed(
            "function w(a, b) { return __DECODE_0__(a, b); }\nw = function () { return 1; };\nw(1, 2);",
        ),
        expects: notes::WRAPPER_BINDING_UNSTABLE,
        mode: Match::Contains,
    },
    Case {
        source: Source::Headed(
            "function w(a, b) { return __DECODE_0__(a, b); }\nglobalThis.w = function () { return 1; };\nw(1, 2);",
        ),
        expects: notes::WRAPPER_GLOBAL_REACH,
        mode: Match::Contains,
    },
    Case {
        source: Source::Headed(
            "f(w(1, 2));\nvar w = function (a, b) { return __DECODE_0__(a, b); };\nw(3, 4);",
        ),
        expects: notes::WRAPPER_READ_BEFORE_DECLARATION,
        mode: Match::Contains,
    },
    Case {
        source: Source::Headed("function w(a, b) { return __DECODE_0__(a, class {}); }\nw(1, 2);"),
        expects: notes::WRAPPER_NESTED_FUNCTION,
        mode: Match::Contains,
    },
    Case {
        source: Source::Headed(
            "function alias(a, b) { return __DECODE_0__(b - 938, a); }\nalias(function () { return 1; }, 5);",
        ),
        expects: notes::WRAPPER_SITE_SCOPED_ARGUMENT,
        mode: Match::Contains,
    },
    Case {
        source: Source::Headed(
            "function w(x, y) { return __DECODE_0__(x + y, x); }\nvar i = 0x0;\nconsole[w(i++, 0x0)]('t');",
        ),
        expects: notes::WRAPPER_SITE_IMPURE_ARGUMENT,
        mode: Match::Contains,
    },
    Case {
        source: Source::Headed(
            "function w(x, y, z) { return __DECODE_0__(x, y); }\nconsole[w(0x0, 0x0, notDeclaredAnywhere)]('t');",
        ),
        expects: notes::WRAPPER_SITE_UNDECLARED_ARGUMENT,
        mode: Match::Contains,
    },
    Case {
        source: Source::Headed(
            "function w(x, y) { return __DECODE_0__(x, 0x0); }\nconsole[w(0x0, 'a' in 0x1)]('t');",
        ),
        expects: notes::WRAPPER_SITE_OBJECT_TEST,
        mode: Match::Contains,
    },
    Case {
        source: Source::Headed(
            "function w(x, y) { return __DECODE_0__(x, y); }\nconsole[w(0x0, NaN = 0x1)]('t');",
        ),
        expects: notes::WRAPPER_SITE_IGNORED_WRITE,
        mode: Match::Contains,
    },
    Case {
        source: Source::Headed(
            "var s = unknownGlobal;\nfunction w(x, y) { return __DECODE_0__(x + s, y); }\nfunction caller() { var s = 0x1; return w(0x0, 0x0); }\nconsole[caller()]('t');",
        ),
        expects: notes::WRAPPER_BODY_NOT_SELF_CONTAINED,
        mode: Match::Contains,
    },
    Case {
        source: Source::Headed(
            "function alias(a, b) { return __DECODE_0__(b - 938, a); }\nf(alias);\nalias(4, 5);",
        ),
        expects: notes::WRAPPER_PARTIAL,
        mode: Match::Contains,
    },
    Case {
        source: Source::Headed("console.log(__DECODE_0__(p ? function () {} : 0xc8));"),
        expects: notes::TERNARY_HOLDS_A_SCOPE,
        mode: Match::Contains,
    },
    Case {
        source: Source::Headed("var k = side();\nconsole.log(__DECODE_0__(k));"),
        expects: notes::NO_LITERAL_INITIALISER,
        mode: Match::Contains,
    },
    Case {
        source: Source::Headed(
            "let x;\nconsole.log(__DECODE_0__(x));\nx = 0x0;\nconsole.log(__DECODE_0__(x));",
        ),
        expects: notes::NO_PRECEDING_ASSIGNMENT,
        mode: Match::Contains,
    },
    Case {
        source: Source::Headed(
            "let x;\nx = 0x0;\nconsole.log(__DECODE_0__(x), x = 0x1, __DECODE_0__(x));",
        ),
        expects: notes::WRITTEN_BESIDE_THE_READ,
        mode: Match::Contains,
    },
    Case {
        source: Source::Headed("var x;\nx = 0x0;\nglobalThis.x = 0x1;\nconsole.log(__DECODE_0__(x));"),
        expects: notes::GLOBAL_BINDING_REACHED,
        mode: Match::Contains,
    },
    Case {
        source: Source::Headed("let x;\nif (c) x = 0xd6;\nconsole.log(__DECODE_0__(x));"),
        expects: notes::ASSIGNMENT_NOT_BESIDE_THE_DECLARATION,
        mode: Match::Contains,
    },
    Case {
        source: Source::Headed(
            "function g() { return __DECODE_0__(k); }\nconsole.log(g());\nvar k = 0x1;",
        ),
        expects: notes::USE_BEFORE_INITIALISATION,
        mode: Match::Contains,
    },
    Case {
        source: Source::Headed("let x;\nx = 0xd6;\nx = g();\nconsole.log(__DECODE_0__(x));"),
        expects: notes::NON_LITERAL_WRITE,
        mode: Match::Contains,
    },
    Case {
        source: Source::Headed(
            "var k;\nk = 0x1;\nvar f = function () { return __DECODE_0__(k); };\nf();",
        ),
        expects: notes::REFERENCE_NOT_DOMINATED,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole(A_DECODER_THAT_BAILS),
        expects: notes::DECODE_BAILED,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole(A_DECODER_THAT_SPENDS_THE_HEAP_BUDGET),
        expects: notes::DECODE_BUDGET_SPENT,
        mode: Match::Exact,
    },
    Case {
        source: Source::Fueled(spinning_units),
        expects: notes::DECODE_FUEL_SPENT,
        mode: Match::Contains,
    },
    Case {
        source: Source::PointsTo(a_points_to_budget_gadget),
        expects: notes::POINTS_TO_GAVE_UP,
        mode: Match::Exact,
    },
    Case {
        source: Source::Built(a_deep_control_flow_nest),
        expects: notes::CONTROL_FLOW_NEST_TOO_DEEP,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole(A_MUTATING_DECODER),
        expects: notes::DECODER_NOT_READ_ONLY,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole(A_DECODER_READING_OUTER_STATE),
        expects: notes::DECODER_READS_OUTER_BINDING,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole(A_BUILT_IN_REPLACED),
        expects: notes::BUILTIN_PATCHED,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole(TWO_REFUSED_UNITS_WHOSE_ORIGINAL_NAMES_COLLIDE),
        expects: notes::UNSTAMP_BLOCKED,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole(AN_OUT_OF_RANGE_INDEX),
        expects: notes::DECODE_ERROR,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole(AN_OUT_OF_RANGE_INDEX),
        expects: notes::NON_STRING_RESULTS,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole(AN_ARRAY_OF_ARRAYS),
        expects: notes::NON_PRIMITIVE_RESULT,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole(AN_ARRAY_OF_ARRAYS),
        expects: notes::DECODED_CALL_SITES,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole(AN_ARRAY_WITHOUT_A_DECODER),
        expects: notes::MACHINERY_INCOMPLETE,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole(AN_UNATTRIBUTED_DECODER),
        expects: notes::UNATTRIBUTED_DECODER,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole(A_STRING_ARRAY_THAT_ESCAPES),
        expects: notes::STRING_ARRAY_ESCAPES,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole(A_ROTATOR_IN_AN_UNCALLED_FUNCTION),
        expects: notes::ROTATOR_NOT_TOP_LEVEL,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole(A_CALL_BEFORE_THE_ROTATOR),
        expects: notes::CODE_BEFORE_ROTATOR,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole(A_DECODER_BOUND_AFTER_THE_ROTATOR),
        expects: notes::MACHINERY_READ_BEFORE_DECLARATION,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole(A_SECOND_DECODER_BOUND_AFTER_THE_ROTATOR),
        expects: notes::MACHINERY_NOT_INITIALISED,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole(A_REASSIGNED_CONST_DECODER),
        expects: notes::MACHINERY_CONSTANT_WRITTEN,
        mode: Match::Contains,
    },
    Case {
        source: Source::SharedName(WRAPPED_UNIT, "b"),
        expects: notes::MACHINERY_SHARED_GLOBAL,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole(A_ROTATOR_THAT_DEFINES_A_GLOBAL),
        expects: notes::ROTATOR_NOT_SEALED,
        mode: Match::Contains,
    },
    Case {
        source: Source::DefaultLane(A_ROTATOR_THAT_HOLDS_A_CALL_CONTROLLER),
        expects: notes::ROTATOR_HOLDS_PROTECTION,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole(A_DECODER_USED_AS_A_VALUE),
        expects: notes::DECODER_USED_AS_VALUE,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole(A_DECODER_USED_AS_A_VALUE_IN_A_LIVE_GUARDED_BRANCH),
        expects: notes::GUARDED_ESCAPE_LIVE,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole(A_WITH_STATEMENT),
        expects: notes::WITH_STATEMENT,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole(A_DIRECT_EVAL),
        expects: notes::DIRECT_EVAL_SCOPE,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole(A_UNIT_IN_A_BLOCK_CALLED_OUTSIDE_IT),
        expects: notes::MACHINERY_IN_A_BLOCK,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole(A_NAME_SPELLED_IN_A_STRING),
        expects: notes::MACHINERY_NAME_SPELLED,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole(A_DECODER_REASSIGNED),
        expects: notes::DECODER_WRITTEN_OUTSIDE,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole(AN_ARRAY_DECLARED_TWICE),
        expects: notes::MACHINERY_REDECLARED,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole(AN_ARRAY_NAME_DECLARED_IN_A_BLOCK),
        expects: notes::MACHINERY_REDECLARED,
        mode: Match::Contains,
    },
    Case {
        source: Source::DefaultLane(A_PLAIN_ARRAY_READ_THROUGH_THE_GLOBAL_OBJECT),
        expects: notes::LEGACY_ARRAY_REACHED,
        mode: Match::Contains,
    },
    Case {
        source: Source::SharedName(A_PLAIN_ARRAY_READ_BY_A_DECODER, "qa"),
        expects: notes::LEGACY_ARRAY_SHARED_GLOBAL,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole(A_PLAIN_ARRAY_READ_BY_A_DECODER_CALLED_FIRST),
        expects: notes::LEGACY_DECODER_BEFORE_ARRAY,
        mode: Match::Contains,
    },
    Case {
        source: Source::DefaultLane(A_BUILT_IN_REPLACED_THROUGH_AN_ALIAS),
        expects: notes::BUILTIN_ALIAS_PATCHED,
        mode: Match::Contains,
    },
    Case {
        source: Source::DefaultLane(A_WRAPPER_WITH_A_REPEATED_PARAMETER),
        expects: notes::WRAPPER_SIGNATURE_NOT_PLAIN,
        mode: Match::Contains,
    },
    Case {
        source: Source::DefaultLane(AN_INPUT_DECLARING_THE_RESERVED_NAMES),
        expects: notes::MACHINERY_NAME_BOUND,
        mode: Match::Contains,
    },
    Case {
        source: Source::DefaultLane(A_PLAIN_ARRAY_ROTATED_AFTER_CODE),
        expects: notes::LEGACY_ROTATOR_AFTER_CODE,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole(AN_ARRAY_READING_A_DECLARED_UNDEFINED),
        expects: notes::STRING_ARRAY_DECLARED_UNDEFINED,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole(AN_UNDECODABLE_CALL),
        expects: notes::MACHINERY_REFERENCES_KEPT,
        mode: Match::Contains,
    },
    Case {
        source: Source::DefaultLane(A_UNIT_REACHED_THROUGH_THE_GLOBAL_OBJECT),
        expects: notes::STRING_ARRAY_GLOBAL_REACH,
        mode: Match::Contains,
    },
    Case {
        source: Source::DefaultLane(A_BOOTSTRAP_WHOSE_TABLE_IS_WRITTEN),
        expects: notes::WEBPACK_BOOTSTRAP_UNPROVEN,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole(A_UNIT_WHOSE_GLOBAL_NAMES_ARE_LISTED),
        expects: notes::MACHINERY_NAME_OBSERVED,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole(A_GLOBAL_HANDED_TO_A_REQUIRED_PATH),
        expects: notes::MACHINERY_REMOVED_UNDER_OUTSIDE_PREMISE,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole(A_LABELLED_DECODER),
        expects: notes::MACHINERY_NOT_A_LIST_MEMBER,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole(AN_UNCALLED_DECODER_WITH_AN_EFFECT),
        expects: notes::ROTATION_NOT_QUIET,
        mode: Match::Contains,
    },
    Case {
        source: Source::RegexpRerun(A_DECODER_WHOSE_REGEXP_IS_READ_LATER),
        expects: notes::DECODER_REGEXP_STATICS,
        mode: Match::Contains,
    },
    Case {
        source: Source::Built(rotators_that_never_end),
        expects: notes::ROTATION_STEPS_SPENT,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole(A_CONTROL_FLOW_OBJECT_MISSING_A_KEY),
        expects: notes::CONTROL_FLOW_MISSING_PROP,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole(A_CONTROL_FLOW_OBJECT_MISSING_A_KEY),
        expects: notes::CONTROL_FLOW_OBJECT_PARTIAL,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole(
            "function hi() {\n  var obj = { aaaaa: '1' };\n  obj['aaaaa'] = '2';\n  var alias = obj;\n  console.log(alias.aaaaa);\n}",
        ),
        expects: notes::CONTROL_FLOW_DUPLICATE_KEY,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole("function hi(k) {\n  console.log({ [k]: 'aaa', bbbbb: 'x' }.bbbbb);\n}"),
        expects: notes::CONTROL_FLOW_NON_CONSTANT_KEY,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole(
            "function hi() {\n  var obj = { aaaaa: function (x, y) { return x + y; } };\n  return obj.aaaaa;\n}",
        ),
        expects: notes::CONTROL_FLOW_UNCALLED_FUNCTION_PROPERTY,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole(
            "function f() { return o.aaaaa; }\nf();\nvar o = { aaaaa: 'x' };\nconsole.log(o.aaaaa);",
        ),
        expects: notes::CONTROL_FLOW_USE_BEFORE_INIT,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole(
            "function outer(y) {\n  if (\"a\" === \"a\") {\n    let y = 1;\n    console.log(({ abcde: function (a, b) { return a + b; } }).abcde(y, 1));\n  }\n  return y;\n}\nconsole.log(outer(10));",
        ),
        expects: notes::CONTROL_FLOW_RENAMED_BEFORE_INSERTION,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole(
            "function hi(s) {\n  var obj = { rLxJs: 'x', aokfw: function (a, b) { return a + b; } };\n  (function () { eval(s); })();\n  console.log(obj.aokfw(obj.rLxJs, 1));\n}",
        ),
        expects: notes::CONTROL_FLOW_DIRECT_EVAL,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole(
            "function hi(w) {\n  var obj = { rLxJs: 'x', aokfw: function (a, b) { return a + b; } };\n  with (w) {\n    console.log(obj.aokfw(obj.rLxJs, 1));\n  }\n}",
        ),
        expects: notes::CONTROL_FLOW_WITH,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole(
            "var obj = { rLxJs: 'x', aokfw: function (a, b) { return a + b; } };\nglobalThis.obj.rLxJs = 'y';\nconsole.log(obj.aokfw(obj.rLxJs, 1));",
        ),
        expects: notes::CONTROL_FLOW_GLOBAL_REACH,
        mode: Match::Contains,
    },
    Case {
        source: Source::Superset(A_DISPATCH_OBJECT_WRITTEN_OUTSIDE_ITS_DEAD_BRANCH),
        expects: notes::CONTROL_FLOW_LIVE_MUTATION,
        mode: Match::Contains,
    },
    Case {
        source: Source::Superset(A_DEAD_WRITE_INSIDE_A_LIVE_STATEMENT),
        expects: notes::CONTROL_FLOW_DEAD_WRITE_KEPT,
        mode: Match::Contains,
    },
    Case {
        source: Source::Superset(A_LOGICAL_FORWARDER_GIVEN_AN_UNRESOLVED_ARGUMENT),
        expects: notes::LOGICAL_FORWARDER_ARGUMENT,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole(
            "function hi() {\n  var d = '0|9'.split('|');\n  var e = 0;\n  while (!![]) {\n    switch (d[e++]) {\n      case '0':\n        a();\n        continue;\n    }\n    break;\n  }\n}",
        ),
        expects: notes::SWITCH_SEQUENCE,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole(
            "function hi() {\n  var d = '0|1'.split('|');\n  var e = 0;\n  while (!![]) {\n    switch (d[e++]) {\n      case '0':\n        a();\n      case '1':\n        b();\n        continue;\n    }\n    break;\n  }\n}",
        ),
        expects: notes::SWITCH_FALLTHROUGH,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole(
            "function hi() {\n  var d = '0|1'.split('|');\n  var e = 0;\n  while (!![]) {\n    switch (d[e++]) {\n      case '0':\n        a();\n        break;\n      case '1':\n        b();\n        continue;\n    }\n    break;\n  }\n}",
        ),
        expects: notes::SWITCH_CASE_EXIT,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole(
            "function hi() {\n  var d = '0'.split('|');\n  var e = 0;\n  while (!![]) {\n    switch (d[e++]) {\n      case '0':\n        let x = 2;\n        a(x);\n        continue;\n    }\n    break;\n  }\n  let x = 1;\n  b(x);\n}",
        ),
        expects: notes::SWITCH_CASE_SHADOW,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole(
            "function hi() {\n  var d = '0|1'.split('|');\n  var e = 0;\n  while (!![]) {\n    switch (d[e++]) {\n      case '0':\n        let x = 2;\n        a(x);\n        continue;\n      case '1':\n        b(x);\n        continue;\n    }\n    break;\n  }\n}",
        ),
        expects: notes::SWITCH_CASE_BINDING_SHARED,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole(
            "function hi() {\n  var d = '0|1'.split('|');\n  var e = 0;\n  while (!![]) {\n    switch (d[e++]) {\n      case '0':\n        {\n          function e() {}\n        }\n        a();\n        continue;\n      case '1':\n        b();\n        continue;\n    }\n    break;\n  }\n}",
        ),
        expects: notes::SWITCH_BINDING_BLOCK_FUNCTION,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole(
            "function hi() {\n  var d = '0|1'.split('|');\n  var e = 0;\n  while (!![]) {\n    switch (d[e++]) {\n      case '0':\n        eval(a);\n        continue;\n      case '1':\n        b();\n        continue;\n    }\n    break;\n  }\n}",
        ),
        expects: notes::SWITCH_BINDING_DIRECT_EVAL,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole(
            "var d = '0|1'.split('|');\nvar e = 0;\nwhile (!![]) {\n  switch (d[e++]) {\n    case '0':\n      globalThis.e = 5;\n      continue;\n    case '1':\n      b();\n      continue;\n  }\n  break;\n}",
        ),
        expects: notes::SWITCH_BINDING_GLOBAL_REACH,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole("log(o);\nconst o = {};\no.a = 1;"),
        expects: notes::MERGE_USE_BEFORE_INIT,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole("atob(\"-\");"),
        expects: notes::GLOBAL_NOT_EVALUATED,
        mode: Match::Contains,
    },
    Case {
        source: Source::DefaultLane(
            "unescape = function (s) {\n  return s;\n};\nlog(unescape(\"%41\"));",
        ),
        expects: notes::GLOBAL_REBOUND,
        mode: Match::Contains,
    },
    Case {
        source: Source::DefaultLane(
            "globalThis.atob = function (s) {\n  return s;\n};\nlog(atob(\"aGk=\"));",
        ),
        expects: notes::GLOBAL_PATCHED,
        mode: Match::Contains,
    },
    Case {
        source: Source::Built(a_reachability_chain_past_the_budget),
        expects: notes::INIT_ORDER_BUDGET,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole(A_SELF_DEFENDING_CONTROLLER_THAT_ESCAPES),
        expects: notes::SELF_DEFENDING_REFERENCE_KEPT,
        mode: Match::Contains,
    },
    Case {
        source: Source::DefaultLane(A_SELF_DEFENDING_CALLBACK_WITH_A_PATCHED_BUILT_IN),
        expects: notes::SELF_DEFENDING_BUILTIN_PATCHED,
        mode: Match::Contains,
    },
    Case {
        source: Source::WholeRerun(LAYERED_CONSOLE_SILENCING),
        expects: notes::PROTECTIONS_KEPT_TOGETHER,
        mode: Match::Contains,
    },
    Case {
        source: Source::DefaultLane(A_DOMAIN_LOCK),
        expects: notes::DOMAIN_LOCK_KEPT,
        mode: Match::Contains,
    },
    Case {
        source: Source::WholeRerun(A_TIMED_DEBUG_PROTECTION_BESIDE_A_CONTROLLER),
        expects: notes::DEBUG_PROTECTION_KEPT_WITH_CONTROLLER,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole(A_DEBUG_PROTECTION_THAT_ESCAPES),
        expects: notes::DEBUG_PROTECTION_REFERENCE_KEPT,
        mode: Match::Contains,
    },
    Case {
        source: Source::DefaultLane(A_TIMED_DEBUG_PROTECTION_THAT_ESCAPES),
        expects: notes::DEBUG_PROTECTION_KEPT_STILL_RUNNING,
        mode: Match::Contains,
    },
    Case {
        source: Source::DefaultLane(A_SELF_DEFENDING_CONTROLLER_A_GLOBAL_MAY_LIST),
        expects: notes::SELF_DEFENDING_GLOBAL_REACH,
        mode: Match::Contains,
    },
    Case {
        source: Source::DefaultLane(A_DEBUG_PROTECTION_A_GLOBAL_MAY_LIST),
        expects: notes::DEBUG_PROTECTION_GLOBAL_REACH,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole(A_SELF_DEFENDING_CONTROLLER_THAT_BLOCKS_A_HOIST),
        expects: notes::PROTECTION_HOIST_BLOCKER_KEPT,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole("with (globalThis) { console.log(1); }"),
        expects: notes::SCOPE_HAZARD,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole("const obj = {};\nobj[key] = 1;\nlog(obj);"),
        expects: notes::MERGE_ADOPTED_DYNAMIC_KEY,
        mode: Match::Contains,
    },
    Case {
        source: Source::Whole("console.log(1 + 2);"),
        expects: notes::NO_STRING_ARRAY_NOTE,
        mode: Match::Contains,
    },
    Case {
        source: Source::Superset("function f(c) {\n  c = 2;\n  return arguments[0];\n}"),
        expects: notes::VAR_FUNCTION_READS_ARGUMENTS,
        mode: Match::Contains,
    },
    Case {
        source: Source::Superset(
            "function f(c) {\n  c = 2;\n  return g();\n}\nfunction g() {\n  return f[\"arguments\"][0];\n}",
        ),
        expects: notes::VAR_ARGUMENTS_PROPERTY_ALIAS,
        mode: Match::Contains,
    },
    Case {
        source: Source::Superset("function f(c) {\n  c = 1;\n  c = 2;\n  return c;\n}"),
        expects: notes::VAR_PARAMETER_WRITTEN_AGAIN,
        mode: Match::Contains,
    },
    Case {
        source: Source::Superset("function f(c) {\n  console.log(c);\n  c = 2;\n}"),
        expects: notes::VAR_PARAMETER_USED_BEFORE_THE_ASSIGNMENT,
        mode: Match::Contains,
    },
    Case {
        source: Source::Superset(
            "function h() {\n  var y;\n  Func(y);\n  y = \"z\";\n  return y;\n}",
        ),
        expects: notes::DEAD_ASSIGNMENT_READ_BEFORE_THE_WRITE,
        mode: Match::Contains,
    },
    Case {
        source: Source::DefaultLane(
            "function g() {\n  if (\"a\" !== \"a\") {\n    {\n      function f() {}\n    }\n  }\n  return f;\n}",
        ),
        expects: notes::DEAD_CODE_DISCARDED_FUNCTION,
        mode: Match::Contains,
    },
];
