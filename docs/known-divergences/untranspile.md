# Known divergences: Untranspile

The untranspile passes turn transpiler output back into the syntax it was compiled
from: TypeScript, Babel, esbuild and SWC downlevel helpers, destructuring, `var` and `function`
forms. The reference deobfuscator has no counterpart, so every pass is outside the conservative comparison mode and the conservative comparison mode runs none of
them. A rewrite that is exact only under a named assumption about the program's runtime data or
callers is an `--unsafe` rewrite, and each such assumption gets a bullet below.

## `untranspile-helpers` (the helper framework and the spread helpers)

- **What counts as a helper.** A function declaration, or a `var` initialised with a function, an
  arrow, TypeScript's `(this && this.X) || function` (only at the top of the program; outside an ES
  module only with `--unsafe`) or one of esbuild's `Object.*` aliases, is a helper when its body's
  structural fingerprint (every node, operator, property key and literal; names, parentheses and the
  `!0`/`!1`/`void 0` spellings ignored) equals a known version in
  `crates/untwist-unminify/src/untranspile/shapes/`, every helper it calls is itself an identified
  helper of the expected kind, its binding is written only by its own body and not redeclared, and
  the program has no direct `eval` or `with`. Call sites resolve by symbol, so a shadowing local of
  the same name is never the helper. Each known version names the fixture that produces it. A helper
  named like a known one whose body matches no version is left in place with one note. Helpers are
  recognised in the traversal that reaches their definition, so a call site that runs before the
  definition in program order stays as it is. Identity is a 128-bit SHA-256 prefix of the normalised
  token stream (string and number literals included), so a file cannot pass a different body off as
  a known helper. A helper stored in a `var` (TypeScript's and esbuild's) is recognised only when
  its declaration is a direct statement of its program or function body and every statement before
  it in that body runs no code (function declarations, literals, plain reads, `exports.x = void 0`,
  the `__esModule` definition, other helpers). With `--unsafe` code may run in front when it cannot
  call the helper: the statements before the declaration name neither the helper nor a function
  declaration of that body that reads it, directly or through other such functions. Only a function
  declaration can hold the helper before its declaration runs, so nothing else can call it early.
  Two more rules apply then. At the top level of a script, a function declaration that reads the
  helper is a property of the global object, so the helper is kept when the code in front holds the
  global object as a value, can turn text into code (`Function`, `eval` or a read of `constructor`
  other than `x.constructor.name`) or spells the function's name as a property or in a string, and
  always when other scripts are given beside it. What a value read by a key the scan cannot resolve
  is taken for is in [Safe and unsafe lanes](../lanes.md). The `(this && this.X) || function` form
  is kept when the code in front lets `this`, `exports` or `module` escape or spells `X` as a
  property or in a string. `Object.defineProperty(exports, key, …)` with a key that is not a string
  literal or a `Symbol.x` counts as an escape. A write of `X` that reaches this file's exports in
  another way (`require.cache`, or another file through `require.main.exports` or a circular
  `require`) is not looked for: the `--unsafe` assumption on top-level `this` below covers it.
  Otherwise the
  initialiser may not have run when a call arrives. TypeScript's `var __x = (this && this.__x) ||
  function …` form is recognised in the default mode only in an ES module, where top-level `this` is
  undefined; in a script or CommonJS file the left side may hold another value (`--unsafe`
  recognises it there too, see below). Where a bundler wrote the left side as a constant,
  `(undefined && undefined.__x) || function …` or `void 0 && (void 0).__x || function …`, or where
  another pass already folded it to `function …` or `(0, function …)`, both lanes recognise the
  helper by the same fingerprint, as long as `undefined` is the global and not a local binding. A
  `var` or function helper at the top level of a script is a property of the global object, so it is
  recognised only when the program writes no property of that name on `globalThis`, `window`,
  `self`, `global` or `this` (also in a non-strict function, where `this` may be the global object),
  no computed key there other than a string or integer literal, and defines nothing there with
  `Object.defineProperty`/`defineProperties`/`assign` or `Reflect.set`/`defineProperty`. Each
  refusal leaves the helper in place with one note.
- **A circular import can call an exported function early, so its helper is kept, in both lanes.**
  The files a module imports run before it, and one that imports it back can already call its
  exported function declarations, while a helper `var` is still `undefined`: that call throws a
  `TypeError` in the input and must in the output. In an ES module that imports or re-exports from
  anything but a node built-in (a package can import the file back too), a helper `var` is therefore
  kept when an exported function declaration (`export function f`, `export default function`,
  `export { f }`, `export { f as g }`) names it, directly or through other function declarations of
  the file. An exported variable or class does not count: it holds nothing before the file runs.
  A file that only uses `import()` does not count either: a file loaded that way that imports this
  one waits for it. Whether there is a cycle is not looked at, so files without one keep such
  helpers too.
- **Built-ins.** Every rewrite relies on the built-ins the helpers and the spread syntax use.
  The first round after a helper is recognised scans the program once: a write, `delete` or
  `Object.defineProperty`-style definition on `Object`, `Array`, `Symbol`, `Function`, `String`,
  one of their prototypes or the global object (restricted, on `Array`, `String` and `Function`
  and their prototypes, to the members the helpers call) keeps every helper, with one note.
  `String.prototype.escape = …` does not count; `Array.prototype.concat = …` does. If one of
  those objects escapes into a value (`var root = globalThis`, `var proto = Array.prototype`,
  `f([].constructor)`, `var p = x.__proto__`), is written through a value that may reach it (a
  write through `x.__proto__`, `x.constructor`, `x.constructor.prototype`,
  `Object.getPrototypeOf(x)`, `Reflect.getPrototypeOf(x)` or `Reflect.get(x, k)`, a write of a
  relied-on name such as `x.Array = …` on any object, a write of such a name or an unknown key
  through `this` in a non-strict function, or a definer call on one of those values; `this` there
  escaping into a value counts as the global object escaping),
  or the program runs code from text (`Function(…)`, an indirect `eval`, `setTimeout` with
  anything but a function, `vm.runInThisContext`),
  only `--unsafe` rewrites, under the assumption that **an aliased built-in object, or one
  reached through a value, is never modified, and code run from text modifies none**. The scan and the rewrites happen in the round after the helpers are recognised;
  when nothing else in the program changed, the pass asks the driver for that round itself, so
  a program that is already formatted still converts
  (`fixtures/untranspile/hand/formatted-spread.js`).
- **Safe rewrites** (default and `--unsafe`): `__spreadArray(to, [ … ], pack)` with array
  literals (`pack` false keeps holes as elisions; `pack` true refuses a literal with holes);
  `_toConsumableArray` of an array literal without holes, a string or a template literal;
  `[ … ].concat([ … ], …)` with only array literals; object spread helpers whose sources are
  `null`, `undefined`, strings or object literals of data members (inlined), with Babel's even
  positions, esbuild's `__spreadProps` and SWC's `_object_spread_props` inlining the literal's
  members as written and Babel's `_defineProperty({}, k, v)` chains becoming computed members
  when `k` is a literal or `v` cannot run code. A literal member `__proto__: v`, a member that
  uses `super`, or (for `__assign`) an accessor or a possibly-`__proto__` key refuses. In one call
  with several sources, a source after one whose copy can run code must itself be inert.
- **An object spread keeps the helper's key order in V8.** V8 lists the keys of a literal that
  starts with a spread in another order than the spec when a plain key is repeated or is an accessor
  (see `computed-properties` in `unminify.md`). When the written literal would list its keys in
  another order than the helper did, the earlier key gets brackets: `__assign(__assign({}, s), { a: 1,
  d: 1, a: 2 })` becomes `{...s, ["a"]: 1, d: 1, a: 2}`. When no brackets give the helper's order
  (`__assign({ x: 1 }, { ...s, a: 1, d: 1, a: 2 })`) or the literal is past the step limits given
  there, the call stays. This holds for both lanes and
  for `$jscomp.assign`. A call also stays when a getter or setter of a later argument could join its
  counterpart from an earlier one: the helper replaces it, a literal would hold both.
- **`--unsafe` rewrites**, one assumption each:
  - Babel and SWC `_toConsumableArray(x)` → `[...x]`: **the value is iterable or an array read
    in index order** — no array has its own or a non-default `Symbol.iterator`, is a proxy or
    changes its length while copied, and no non-iterable passed has a `"@@iterator"` key or an
    `Arguments`, typed-array, `Map` or `Set` tag (the helper copies those by index, spread
    throws).
  - TypeScript `__spreadArray(to, x, true)` → `[...to, ...x]`: **the spread value is an array**
    (the helper reads `length` and indexes; spread iterates). A literal that is never an array
    (a string, `undefined`, `new …`) refuses. `fixtures/untranspile/ts/generators.es5{,.min}.js`
    spread generator objects, print differently after the rewrite, and are the assumption's
    witness on `xtask/diff-behaviour-allowlist.txt` for the default lane.
  - TypeScript `__spreadArray(to, __read(x), false)` → `[...to, ...x]`: **the value is iterable
    and its iterator's `next` and its results' `value` never throw** (`__read` then calls
    `return`, spread does not; `__read` returns a non-iterable unchanged).
  - TypeScript `__assign` (`Object.assign`) with a source that is not a literal: **no source has
    an own `__proto__` property** (`Object.assign` sets the target's prototype through the
    inherited setter, spread defines an own property). `fixtures/untranspile/hand/assign-proto-source.js`
    is the witness: it matches in the default lane and is allowlisted in the `--unsafe` lanes.
  - Babel `_objectSpread2`, SWC `_object_spread` and esbuild `__spreadValues` with a source that is
    not a literal: **no source is a proxy or has a getter that adds, deletes or changes the
    enumerability of its own properties while it is copied** (the helpers list the keys first;
    spread checks each one as it copies).
  - TypeScript's `var __x = (this && this.__x) || function …` at the top of a script or CommonJS
    file is the helper: **top-level `this` has no own or inherited `__x` property when the
    declaration runs** (no other script, host or wrapper put one on the global object or on
    `module.exports`). In an ES module `this` is undefined and the default mode recognises it.
  - Removing a helper defined at the top level of a script: **the program never reads a removed
    helper through the global object**. Helpers inside a function or a module are removed in the
    default mode once nothing references them.
- `__spreadArray(to, x, false)` with a non-literal `x` (TypeScript's argument spread), `__spread`,
  Babel's `_extends`, TypeScript's `es2015` `Object.assign` calls and `.apply(thisArg, [...x])`
  call spreads are not rewritten: the first keeps holes that spread would fill, and the others
  have no generated fixture yet.

## `untranspile-closure` (Google Closure Compiler's `$jscomp` runtime)

Closure Compiler's ES5 output starts with its runtime: the `$jscomp` namespace in `SIMPLE`
output (`$jscomp.global`, `$jscomp.polyfill`, `$jscomp.makeIterator`, ...), and the same code
inlined under one-letter names in `ADVANCED` output. The pass runs once, before every other
unminify pass, on the program as the deobfuscate stage left it.

- **What counts as the runtime.** In `SIMPLE` output, `var $jscomp = $jscomp || {}` at the top
  level, and every top-level statement `$jscomp.a.b = value`. `$jscomp` must be used only as the
  object of a static member chain: a computed key, `delete`, an update, a compound assignment or
  any other use of the name keeps everything. Each definition's value must match a known version
  in `crates/untwist-unminify/src/untranspile/closure/prints.rs` (the same 128-bit structural
  fingerprint as the helper framework above), be written exactly once, never be written inside a
  function, and, for a value that is not a function, never have a member written
  (`$jscomp.global.x = 1` keeps `$jscomp.global`). In `ADVANCED` output a top-level function
  declaration or `var` initialiser is a runtime helper when its fingerprint is known, its binding
  is written only by its own body, and every helper it reads is itself known and of the expected
  kind. A definition is trusted only when everything it reads is trusted and, for a value that
  runs when it is defined, defined before it. Anything modified, shadowed or unknown stays as
  written. A second declaration of `$jscomp` (`var $jscomp = {...}`) keeps everything. In the
  default lane, a classic script that mentions the runtime's name as a member of what may be the
  global object (`globalThis.$jscomp = v`, `this.l = v` for an `ADVANCED` helper `l`) keeps the
  registrations after the first statement that may run other code, `$jscomp.global` and the helper
  calls. `ADVANCED` output can use one short name for a helper and for a field, so a constructor
  with `this.l = v` has the same effect: four of the `ADVANCED` fixtures keep destructuring in its
  lowered form for that reason. `--unsafe` does not look for this (guarantees.md: no code observes
  a script's top-level bindings through the global object).
- **Order.** The runtime is trusted for a rewrite only when it is defined before the first
  statement that may run other code: anything but the runtime itself, function declarations,
  `var`s of functions or of another binding, methods assigned to a declared function's
  `prototype`, Closure's own `setPrototypeOf` probe, polyfill registrations of the two kinds
  below, `var`s of a literal, and `var`s of template objects made by the trusted template helpers from arrays of
  string literals (Closure declares them before the rest of its runtime, so a helper such as
  `getRestArguments` defined after them is still usable).
- **`$jscomp.global` becomes `globalThis`** (default lane). Closure computes it from
  `globalThis` when node has it, which node 22 always does. Not when the program declares
  `globalThis`, assigns to it, or names it as a property or in a string, not when another input
  does, and not when the built-in scan of the rewritten program is not clean: then the runtime may
  have been replaced (`var g = globalThis; g.$jscomp = ...`). **Known gap:** a
  `super` call or `new this(...)` is enough for the scan to refuse, so output with inherited classes
  often keeps `$jscomp.global`. Beside another script the name
  always stays: the scan then counts every top-level binding as reachable from outside.
- **Polyfill registrations are removed** (default lane) when the polyfilled name is one node 22
  has (a fixed list in `closure/polyfill.rs`), the call is the trusted `$jscomp.polyfill` (or
  its `ADVANCED` copy) with literal arguments, and the polyfill either returns node's own value
  before it runs anything else (`if (a) return a;`, `return a ? a : …`, `return a || …`; its
  parameters are plain names, and no inner function takes the first one's name), or is a known
  version whose feature test node 22 passes (`Map`, `Set`, `WeakMap`, `Promise`,
  `Reflect.construct`, ...). Such a call installs nothing on node. A registration before the
  first statement that may run other code needs nothing more: no code of the program has run
  yet. A later one needs the built-in scan (outside the runtime and the removed calls) to find
  the built-ins unwritten. When that scan fails, the later ones stay, the scan runs again with
  them in it, and that result decides the other rewrites. A script that declares the name of a
  built-in the runtime uses (`var Map`, `function Map() {}`) has no registration in the first
  group. With several scripts in one run, nothing of this is removed when another script
  declares, writes or may patch a built-in the runtime uses, or names the runtime anywhere: as a
  variable, a property or a string, in whichever order the files are given. In the default lane
  the same holds when another script reads the global object with a key that is not written out
  (`globalThis[k]`). **Known gap:** `ADVANCED` names are short, so an `ADVANCED` file next to an
  ordinary minified script often keeps its polyfills and helpers too, because the two share a
  variable or property name. The note `UNTRANSPILE_CLOSURE_SHARED` names the input. **Known
  gap:** another Closure output counts as such a script, so two Closure files in one run keep
  their polyfills and helpers in both lanes. Run them one at a time to get the cleanup. In the
  pairs tried, the default lane's separate outputs still ran like the inputs when loaded
  together; treat separate `--unsafe` outputs as code to read, not to load together. The
  feature-tested ones also need no kept registration for a name node has. Anything else stays,
  with one note.
- **Iterator helpers (`--unsafe` only).** `var it = $jscomp.makeIterator(x), step = it.next();
  try { for (; !step.done; step = it.next()) { … } } finally { $jscomp.iteratorClose(it, step); }`
  becomes `for (var v of x) { … }` when the body starts with `var v = step.value` (or a fresh
  `const` binding replaces every `step.value` read, none inside a nested function) and `it` and
  `step` are used nowhere else. A loop whose test also holds the exit the body would take
  (`!step.done && step.value !== 1`, as `ADVANCED` output folds `if (v === 1) break;` into it)
  becomes `for (const v of x) { if (v === 1) break; … }`: both test the condition after `next()`
  and before the body, and both close the iterator when it ends the loop or throws.
  `[].concat($jscomp.arrayFromIterable(a), [1])` becomes
  `[...a, 1]`, and the argument list of a spread call, `f.apply(t,
  $jscomp.arrayFromIterable(a))`, becomes `f.apply(t, [...a])`. Assumptions: **the value is iterable** (`makeIterator` also walks an array-like
  object by index), **`next()` does not throw** (the helper then calls `return`), **a `return`
  result is an object**, and **an array spread through `arrayFromIterable` has no holes and the
  default iterator** (`concat` keeps holes and reads `Symbol.isConcatSpreadable`), and **`apply`
  is `Function.prototype.apply`** (the helper hands an array over as it is, so only `apply`'s own
  copy of the arguments is seen).
- **Array destructuring.** `var it = $jscomp.makeIterator(x), a = it.next().value; it.next();
  var t = it.next().value, b = t === void 0 ? 10 : t, rest = $jscomp.arrayFromIterator(it);`
  becomes `var [a, , b = 10, ...rest] = x;`, and the same run of assignments (`m =
  it.next().value; n = it.next().value;`) becomes `[m, n] = x;`, when `it` (and each default's
  temporary) is read nowhere else and every element binds or assigns alike. The default lane does
  this only for an array or string literal `x` and when the built-in scan passes; `--unsafe` does
  it for any `x`, assuming **the value is iterable**, **nothing observes whether its iterator
  is closed**: native destructuring calls the iterator's `return` when it stops early, Closure's
  runs do not, and **the result that ends the iterator has no value**: Closure's run reads
  `next().value` for every element, so it binds a generator's return value and keeps calling
  `next` after the end, where native destructuring binds `undefined` and stops. This is how the
  source Closure compiled behaves, and the fixtures' destructured values are arrays and strings.
  Two more run endings join the pattern: an iterator whose own binding takes the last value
  (`f = f.next().value`, read only by later statements of the same function and not by a nested
  function) becomes the last element, and a read `it.next().value` that is the first thing the
  next statement evaluates (the first element of an array, the left operand, the object of a
  member read) becomes an element named after the iterator. When such a pattern assigns to a
  plain parameter as the function's first statement (`var d; [c, d] = c;`), `--unsafe` moves it
  into the parameter list (`function swap([c, d])`) if the function is not a generator, async,
  getter or setter, has plain distinct parameters, no `"use strict"` directive and no `arguments`
  read, the pattern's names are that parameter or variables declared only there, and every
  default reads only outer bindings, earlier parameters and earlier names of the pattern (a
  parameter list with a default gets its own scope, which does not see the body's functions and
  variables) and makes no function or class.
- **Inlined `makeIterator` (`--unsafe` only).** `ADVANCED` output may inline the helper at its
  one call: `var t = typeof Symbol != "undefined" && Symbol.iterator && x[Symbol.iterator]; if (t)
  r = t.call(x); else if (typeof x.length == "number") r = {next: …}; else throw Error(String(x)
  + " is not an iterable or ArrayLike");`. When `t` is read only by that `if`, `r` is written only
  there, and the program has no `with` and leaves `Symbol`, `String` and `Error` alone, the `if`
  becomes `r = x[Symbol.iterator]();`, and when it is followed by `var u = r, a = u.next().value,
  b = u.next().value;` with `r` and `u` read nowhere else, the whole run becomes `var [a, b] =
  x;`. Both rest on the destructuring assumptions above: the value is iterable (the array-like
  branch never runs), nothing observes whether the iterator is closed, and the result that ends
  it has no value. They also assume the iterator method's `call` is `Function.prototype.call`
  (Closure's `t.call(x)` would run an own `call`), and they read `x` once where Closure reads it
  twice, so a site whose `x` is written inside another function (a getter could run that write
  between the two reads) is kept.
- **ADVANCED inlined iterator helpers (`--unsafe` only).** `ADVANCED` output inlines three more
  helpers. A rest element is the loop `for (var d, e = []; !(d = it.next()).done;) e.push(d.value);`
  (the loop's head may also carry the run's earlier declarators, which move to a `var` before it);
  when `d` is read only there it becomes `...e` of the run's pattern. A for-of's `iteratorClose`
  is the finally block `var q = key, r; q && !q.done && (r = it["return"]) && r.call(it);` (or the
  same as an `if`); when `q` and `r` are read only there the loop is restored like one closed by
  the helper. A single `var p = makeIterator(x).next().value` becomes `var [p] = x`. The renamed
  `assign` is recognised by its exact print. These rest on the destructuring and for-of
  assumptions above, and on the unsafe lane's premise that `Array.prototype.push` is unpatched.
- **Object destructuring.** Closure lowers `var {x, y: why = 2, z: {deep} = {}} = src` to a
  temporary and member reads: `var t = src, x = t.x, u = t.y, why = u === void 0 ? 2 : u, ...`.
  A temporary that is never written, followed directly by declarators that read its properties
  (a static name, a string or number literal, or a declared binding as a computed key), becomes
  one object pattern, nested where the temporary is the last binding of an earlier object pattern
  (under `--unsafe` also of an array pattern: an array pattern closes its iterator before the
  next declarator reads the element, a nested pattern reads it first);
  defaults come back when the default's temporary is read only by its test. When the temporary
  is also read elsewhere the pattern reads it (`var {x} = t`). Both lanes: the pattern makes the
  same reads in the same order. A pattern throws for a `null` or `undefined` source where the
  member read throws, with another engine message (premise 13 of
  [guarantees](../guarantees.md)), and an anonymous function default stays
  unnamed in the default lane (`f = (0, function () {})`). The default lane keeps a top-level
  temporary, which is a script binding, and its reads.
- **Object spread and rest (`--unsafe` only).** `$jscomp.assign({}, a, b, {c: 1})` becomes
  `{...a, ...b, c: 1}` when every operand after the first is one a getter of an earlier operand
  cannot change: a literal, a function, an array or object literal of those, or a `var`,
  parameter or function binding that is never written (a `let`, `const` or class binding may
  still be in its dead zone, and its error must come before an earlier operand's getters run). An object literal operand with only plain `key: value` properties (no
  `__proto__`, no accessor or method) is written into the new object. A rest element comes back
  from Closure's copy and deletes: an object pattern (or the member reads it came from) followed
  by `var c = $jscomp.assign({}, src)`, one `delete c.key` per key the pattern reads, in its
  order, and `var rest = c` (a `var`: a `let` or `const` rest keeps the copy) becomes `var {a, b, ...rest} = src`, when `c` is read nowhere else.
  `$jscomp.assign` is `Object.assign` on node. Assumptions: **no object spread through it has an
  own `__proto__` key** (`Object.assign` sets the new object's prototype with it, a spread
  defines a property), and **an object Closure destructures with a rest element has no getter
  among the keys the pattern names** (the copy calls such a getter a second time, the rest
  element skips it). Computed keys held in a temporary (`[sym]: picked, ...rest`) keep the copy
  and its deletes.
- **Rest parameters.** A function with plain parameters whose first statement declares `var r =
  $jscomp.getRestArguments.apply(n, arguments)` with `n` its parameter count, or whose first
  statement makes that call once, unconditionally, becomes `function f(…, ...r)` (or
  `...args`), when the body reads `arguments` nowhere else and has no `"use strict"` directive,
  its parameters have distinct names, `r` is not one of them, and the function is not a getter,
  setter or constructor. Both lanes (the default lane when the built-in scan passes); the helper copies the same
  arguments the rest parameter holds.
- **Template objects.** A top-level `var t = $jscomp.createTemplateTagFirstArg(["a", "b"])` (or
  `…WithRaw(cooked, raw)`) read once, as the first argument of a call with one more argument per
  gap, becomes a tagged template, `` tag`a${x}b` ``, when each raw string cooks back to its cooked
  string, and no statement that runs code comes before the declaration. The helper freezes the
  strings and their `raw` array as the native template object is frozen, and the single read
  keeps one object per call site, but the objects differ in two ways a tag can see: the helper's
  `raw` is an enumerable own property, and `createTemplateTagFirstArg` makes `raw` the strings
  array itself. So the default lane (when the built-in scan passes) converts only calls of a
  top-level function declaration whose first parameter is read only as `s.length`, `s[i]`,
  `s.raw.length` or `s.raw[i]`, with `i` a number literal or a local counter that starts at a
  number literal and only changes by `++` or `--`, and that never reads `arguments`;
  `--unsafe` converts any call, assuming **no tag lists the keys of its strings or compares
  `strings.raw` with `strings`**.
- **Per-iteration loop objects.** A `for` loop whose `var o = {i: 0}` (or `{}`) head is
  replaced each turn by `o = {i: o.i, x: void 0}` becomes `for (let i = 0; ...)` with `let x` at
  the top of its body; `o.i` becomes `i`, and each `function (a) { return function () { ... a.i
  ... }; }(o)` that hands the object to a closure becomes the inner function. This happens only
  when every read and write of `o` is one of those: a property it was given, read or written in
  the loop by the function that holds the loop, the reset, or an argument of such a call, and
  every parameter of the call is only read or written through those properties, and no
  property is named `Infinity` or `NaN` (a binding of that name would capture `1/0`); a property read
  as a method call, deleted, or reached any other way keeps the loop as written
  (`UNTRANSPILE_CLOSURE_LOOP_KEPT`). An assignment that is the first mention of a body binding
  becomes its declaration. Both lanes (the default lane when the built-in scan shows that nothing
  writes `Object.prototype`): a fresh object literal whose properties are only read after they
  are written holds the same values as the bindings, and no property name `Object.prototype`
  has is restored. A `for (;;)` loop over `makeIterator` whose iterator replaces a parameter
  (`a = $jscomp.makeIterator(a)`) becomes a `for...of` loop like the declared form.
- **Removing the runtime.** Trusted definitions nothing reads any more, and the `$jscomp`
  namespace once nothing uses it, are removed under `--unsafe`: they are script-level bindings, so
  this is the unsafe lane's premise that nothing reads them through the global object. So are the
  top-level functions and literal `var`s that only a removed polyfill registration read. The
  default lane removes them only where the top level is a function or module scope (a `.cjs` or
  `--source-type commonjs` input, or a module), when the program has no direct `eval` and no
  `with`, and every definition that runs code comes before the first statement that may run other
  code. In a classic script the names stay: another script can read them.
- **Computed members (default lane).** Closure lowers `{[Symbol.iterator]() { … }}` to `var t =
  {}; t[Symbol.iterator] = function () { … };`. When the built-in scan, outside the runtime, finds
  `Object` and `Symbol` unwritten, `Symbol` is the global and the function does not name `t`, the
  assignment moves into the literal it directly follows. Only `Symbol.iterator` and
  `Symbol.asyncIterator` keys are taken. A program with a function that hands out its bare `this`
  (`[Symbol.iterator]() { return this; }`) keeps the assignments: in a sloppy function `this` can
  be the global object, so the scan cannot clear `Symbol`.
- **What the default lane's built-in scan skips.** The scan leaves out the recognised runtime, and
  also `$jscomp$` helper functions nothing reads and definitions only a removed polyfill
  registration read. It skips those last two only when the program has no direct `eval` or `with`
  and no member of `this` or of an undeclared name that could name one of them
  (`globalThis.$jscomp$helper()`, or a key that is not known statically).
- **Classes (`--unsafe` only).** Closure compiles a class to a constructor function, method
  assignments to its `prototype` or to the function itself, accessors defined with
  `$jscomp.global.Object.defineProperties` (both `configurable` and `enumerable` true), and for a
  subclass a call of the trusted `$jscomp.inherits(Child, Parent)`. Every constructor that is the
  child or the parent of such a call, written as a top-level `var C = function (…) {…}` or
  `function C(…) {…}`, becomes `var C = class [extends P] {…}` together with the run of member
  statements and the `inherits` call that directly follow it. A subclass constructor's
  `P.call(this, …)` becomes `super(…)`, `P.apply(this, arguments)` becomes `super(...arguments)`,
  `return $jscomp.construct(P, arguments, this.constructor)` (a built-in parent) becomes the
  default constructor, and Closure's `a = Error.call(this, …); this.message = a.message; "stack"
  in a && (this.stack = a.stack);` becomes `super(…)`. `ADVANCED` output may inline the parent
  constructor instead of calling it: when the subclass constructor starts with statements equal to
  the parent constructor's whole body, where every read of a parent parameter is a read of one
  subclass parameter and every other name is the same binding, those statements become
  `super(…)` with the matching parameters (`void 0` for a parameter the body never reads). Both
  constructors must have plain parameters that nothing writes, and the parent body may not declare
  anything, make a function or class, return, `yield`, `await`, or read `arguments`,
  `new.target` or `super`; `super(…)` then runs the same statements on the same `this` with the
  same values. Inside a converted subclass,
  `P.prototype.k.call(this, …)` (or `P.k.call(this, …)` in a static method) becomes `super.k(…)`
  and `Reflect.get(P.prototype, "k", this)` becomes `super.k`. A class is kept, with one note,
  when its binding is written or redeclared; when it is called without `new` (`C(…)`, a tagged
  template) or through `call`/`apply`/`bind` anywhere but the super call of a converted
  subclass; when its `prototype` is written, deleted or written under a computed key; when it or
  its `prototype` is passed to an `Object.*` or `Reflect.*` function other than
  `getPrototypeOf`, `defineProperties` and `Reflect.get`, or spread; when it is a function
  declaration read before its definition or from a function declaration that stays hoisted; when
  the super call is not a top-level statement of the constructor, comes after a use of `this`, or
  the constructor returns a value; when a parent called with `P.call(this, …)` returns a value or
  is defined after the child; or when the constructor or a method could behave differently as
  strict code (class bodies are strict): `with`, direct `eval`, `delete name`, a write to an
  undeclared name, `arguments` read in a function that writes a parameter, `arguments.callee`,
  `this` in a nested function, a nested function declaration in a block, a legacy octal literal
  or escape, a strict-mode reserved word, or duplicate parameters. A program with a `for…in`
  loop, one that reads `superClass_` from a class or a `.constructor`, or one with a
  `$jscomp.polyfill` call whose factory is not recognised (it may replace `Reflect` or `Object`,
  which `inherits` and `construct` read when they run) keeps every class. The
  rewrite assumes, beyond the unsafe lane's premises:
  - **Methods and accessors are never constructed, and their `prototype` and `name` are never
    read**, as for Babel's classes above.
  - **A class is only ever constructed** where the program does not show a call, and **its
    `prototype` keeps `constructor` pointing at the class** (`$jscomp.construct` uses
    `this.constructor` as `new.target`).
  - **No code lists or inspects the class, its `prototype` or an instance's own keys through an
    alias** (`console.log` of the class or the prototype included): Closure's methods, statics,
    accessors and an Error subclass's `message` are enumerable, a class's are not.
  - **A constructor and its methods are called with an object as `this`, and none of their writes
    fails silently**, so strict code runs them the same.
  - **No code reads `superClass_`** through a value the scan does not see, and an Error subclass
    is never constructed with an undefined message (`this.message = a.message` then makes an own
    `undefined`, `super` leaves the inherited `""`).
  `fixtures/closure/simple-es5--class-identity-1.js` calls its classes without `new` and lists
  their keys with `for…in`; it keeps its classes. A kept subclass's `$jscomp.inherits(C, P)`
  call becomes the four statements `inherits` runs: `C.prototype = Object.create(P.prototype);
  C.prototype.constructor = C; Object.setPrototypeOf(C, P); C.superClass_ = P.prototype;`, so the
  runtime goes once nothing else reads it. This assumes, beyond the unsafe lane's premise that
  `Object.create` and `Object.setPrototypeOf` are the unpatched built-ins, that they exist (Closure
  falls back to a `__proto__` copy or a key-by-key copy when they do not). A program that declares
  its own top-level `Object` keeps the call.
  `ADVANCED` output renames the runtime: `inherits` is recognised by its shape (a function
  fingerprinted with its property names as placeholders: `prototype`, `constructor`,
  `defineProperties`, `getOwnPropertyDescriptor`, `defineProperty` and one more name that is none
  of these, the renamed `superClass_`, which then takes `superClass_`'s place in the checks
  above), reading the trusted `objectCreate` copy and the alias of Closure's `setPrototypeOf`
  probe; exactly one function may have that shape, else every class is kept. The renamed
  `construct` (a `var` holding the IIFE that picks `Reflect.construct`) and its `Reflect.construct`
  polyfill registration are recognised by their exact fingerprints.
- **Generators and async functions (`--unsafe` only).** A `SIMPLE` function whose body is
  `var` declarations and then `return $jscomp.generator.createGenerator(f, function (ctx) { … })`,
  where `f` is the function's own name and is never written, becomes `function* f`, and one that
  returns `(0, $jscomp.asyncExecutePromiseGeneratorProgram)(function (ctx) { … })` becomes an
  `async` function with each yield turned into `await`. The program is read once per address:
  its `ctx.getNextAddressJsc()` tests, `switch` and `&&`/`?:`/comma chains are decided for that
  address, `ctx.yield(v, n)` and `ctx.yieldAll(v, n)` become `yield v` and `yield* v` (the next
  address's `ctx.getYieldResultJsc()` is the received value), `ctx.jumpTo(n)` an edge,
  `ctx.return(v)` a `return`, and `setCatchFinallyBlocks`, `setFinallyBlock`,
  `enterCatchBlock`, `enterFinallyBlock`, `leaveTryBlock` and `leaveFinallyBlock` a `try`
  statement. Every address must reach the same catch and finally addresses as the restored
  `try` gives it, and a jump may leave a `try` with a `finally` only through that `finally`;
  otherwise the function keeps its state machine. `ctx.jumpThroughFinallyBlocks(n)` is such a
  jump, a `break` or `continue` out of the `try`, and `n = 0` is a `return;`. The runtime decides
  by comparing addresses, so the call is restored only when every `finally` the jump leaves has
  an address not below `n` and the `finally` around the target, if any, has one below it. A
  `break` that ends a `for...of` loop from inside such a `try` jumps to the address of the loop's
  own `finally`, which the runtime then runs twice (Closure's output calls the iterator's
  `return` twice), so it keeps the state machine. So does a program that reads `this`,
  `arguments` or `ctx` other than through these calls, that calls `forIn` (it tests `key in
  object` before every step, which throws for a string and asks a proxy where a native `for...in`
  does not), whose program takes no parameter (`ADVANCED` drops it from an async function that only
  throws), or enters a `finally` block with a depth (`enterFinallyBlock(c, f, depth)`,
  `leaveFinallyBlock(n, depth)`) other than the number of `finally` blocks around it, a getter or
  setter, and every
  function when any `$jscomp.generator` or `$jscomp.asyncExecutePromiseGenerator` definition is
  not recognised. The rewrite rests on the generator and async assumptions above: Closure's
  generator object has its own `next`, `throw` and `return` and a native one does not, and
  `asyncExecutePromiseGenerator` adopts each awaited value with `Promise.resolve(v).then(…)`.
  It also assumes **a `yield*` delegate is iterable**: `ctx.yieldAll` goes through
  `makeIterator`, which also walks an array-like value by index, where native `yield*` throws
  `TypeError` (the same holds for the source Closure compiled). An async function whose
  parameters have defaults or patterns keeps its program: a native `async` function turns a
  throw while binding them into a rejection, where the lowered function throws at the call.
  In `ADVANCED` output the runtime has no `$jscomp` namespace and its methods and fields are
  renamed (`ctx.o(2)` for `jumpTo`, `ctx.i` read in place of `getNextAddressJsc()`). The pass
  finds it by shape: the context constructor, the engine, the generator object,
  `createGenerator` (also the copy Closure inlines for a single generator function, which names
  that function itself), the async driver and every method assigned to the context's and the
  engine's `prototype` must match a known fingerprint taken with property names as placeholders,
  and the placeholders must bind to one name each across all of them (two roles never share a
  name, a field never shares a method's name, and no placeholder takes a name the runtime uses
  as is, such as `value` or `next`). Each role then comes from the method's body, not its name,
  and the program's calls and the context's address and received-value reads are mapped to the
  `SIMPLE` vocabulary before the reading above. Every runtime function must be bound once and
  never written, the context and engine constructors must be read only by their own
  `prototype` assignments and the runtime functions that build them, and every method assigned
  to either `prototype` must be recognised; otherwise every generator keeps its state machine.
  A program that reads another context field or calls a method with no restored meaning
  (`forIn`) keeps its own. **Known gap:** a program that replaces a context method through
  its own context (`c.constructor.prototype.yield = f`, `Object.getPrototypeOf(c).yield = f`)
  still has its other generators converted, and they no longer call `f`. Closure never writes
  that code itself. Once no generator needs it, the renamed
  runtime, its `prototype` assignments and Closure's `setPrototypeOf` probe are removed like
  the rest of the runtime.
- **Async generators and `for await` (`--unsafe` only).** A function whose body is only `return
  new $jscomp.AsyncGeneratorWrapper(function* () { … }())`, once the inner program is a
  `function*`, becomes `async function*` with the inner body: `yield new
  $jscomp.AsyncGeneratorWrapper$ActionRecord(AWAIT_VALUE, v)` becomes `await v` and `…(YIELD_VALUE,
  v)` becomes `yield v`, `…(YIELD_STAR, x)` becomes `yield* x`, and a returned `…(YIELD_VALUE, v)`
  becomes `return v`. The inner function must take no parameters, read no `this`, `arguments`
  or `new.target` and yield nothing else; a getter or setter that returns the wrapper keeps it.
  The wrapper delegates like native `yield*` (through `makeAsyncIterator`, forwarding `next`,
  `return` and `throw`, closing the delegate when `throw` is missing), but it ends the delegation
  only on `done === true` and calls a `return` or `throw` it finds with `in`, where native
  `yield*` takes any truthy `done` and skips a method that is `undefined`; so `yield* x` assumes
  **a value an async generator delegates to gives results whose `done` is a boolean, and holds
  no `return` or `throw` that is not a function**. Because a native `yield v` and `return v` await `v` and the
  wrapper does not, every yielded value and every returned value must be one that cannot be a
  thenable: a literal, an operator result, a template, an array literal or an object literal
  with plain keys and no `then`. In an async function or
  async generator, Closure's `for await` lowering (`it = $jscomp.makeAsyncIterator(x)`, a `while
  (true)` loop that awaits `it.next()`, a catch that records the error and a nested `finally`
  that awaits `it.return` and rethrows it) becomes `for await (v of x)` when its step, iterator,
  closer and error temporaries are used nowhere else and no loop of the function holds the
  lowering (the lowering never clears its error record, so a second run rethrows the first run's
  error, which the restored loop does not). Both rest on the async premise above;
  the loop also assumes **`return` gives an object**, which native `for await` checks.
  A function that runs other statements before `return new …Wrapper(…)` keeps them and returns
  the inner function called as an `async function*` instead, so they still run at the call.
  In `ADVANCED` output the wrapper, its action record, frame, queue node and queue (with
  `first`, `drop` and `enqueue` on its `prototype`), the inlined frame runners and
  `makeAsyncIterator` with its sync-iterator adapter are found by shape the same way as the
  generator runtime: each must match a known fingerprint with its renamed fields as placeholders
  bound once across all of them, the wrapper's `prototype` must hold exactly `next`, `return`
  and `throw` and the queue's exactly `first`, `drop` and `enqueue`, and the action kinds are
  Closure's numbers (`0` yields, `2` awaits, `1` delegates and keeps the wrapper). The wrapper
  and the record may only be called with `new`, `makeAsyncIterator` only called, and every other
  part read only by the runtime; otherwise every async generator keeps its wrapper. An async
  function whose call Closure inlined (`driver(new Generator(new Engine(function (ctx) { … })))`)
  becomes `async` like one that calls `asyncExecutePromiseGeneratorProgram`; the engine may be
  read there too.
- **Not restored yet.** `ADVANCED` classes (their constructors inline the parent's body, so
  there is no super call to restore), async generators that delegate with `yield*`,
  `$jscomp.asyncExecutePromiseGeneratorFunction`, nested or object destructuring, and helpers defined after the first user
  statement keep their helpers, and with them the runtime they read; the fixtures in
  `fixtures/closure/` list each one in `EXPECT`.

## `var-to-let` and `function-to-arrow` (the lexical stage)

- **A bare `var x;` in a function body moves down to the first statement that uses `x`.** A
  declaration without an initialiser does nothing where it stands (the binding exists from the
  start of the function), so moving it within the same statement list keeps behaviour. It stays
  in its list (never into or out of a block or a nested function), never passes a `return` or
  `throw`, and is merged into a later `var x = e;` in the same list when nothing between them
  uses `x`. Parameters, Annex B block-function namesakes, `arguments`/`eval`-like names, a
  direct `eval` or `with`, script top levels and functions whose source text is read keep their
  declarations where they are.
- **A direct `eval` keeps every `var` and `let` as written, in every lane.** `--unsafe` otherwise
  assumes a direct `eval` does not observe the local scope (several deobfuscate and unminify passes
  rely on it), but a `let` or `const` made from a `var` turns the eval's own reads and writes into
  errors: `var a = 1; eval("a = a + 1")` would become `const a = 1` and throw, and
  `var r = eval("a"); var a = 1` would read `a` before its `let` initialises. So `var-to-let` (with
  its placement of a trailing `var`) and `let-to-const` refuse a program holding a direct `eval`
  whose text may name a binding, also under `--unsafe`; an eval of a literal that names none
  (`eval("1 + 2")`) does not stop them.
- **`function-to-arrow`, a callback argument (`--unsafe` only).** An anonymous function expression
  passed straight as an argument of a call becomes an arrow when it uses no `this`, `arguments`,
  `new.target` or `super` of its own, is not a generator and has distinct parameters. The rewrite
  assumes the callee never constructs the callback, never reads its `prototype` and never lists its
  own keys: an arrow is not constructible and has no `prototype`, `arguments` or `caller` own
  property. Default and safe modes leave such callbacks alone; a function expression bound to a
  constant that is only ever called directly (`f(…)`) becomes an arrow in every mode outside the conservative comparison mode,
  on the promise that nothing depends on the text of a rewritten function (`guarantees.md`, "What
  neither lane promises"): the text of any function around it changes with it. Code that tests that
  text can tell. A `new RegExp("function *\\( *\\)").test(host.toString())` that matched only the
  converted function turns false in the default lane too. One such test is kept working:
  obfuscator.io's debug protection hands out its inner function and tests its text against
  `function *\( *\)`. So no function inside a one-parameter function is converted, callbacks under
  `--unsafe` included, when that function declares a one-parameter function and returns it, directly
  or as the value of a conditional, from a `try` with a `catch`, whatever branches or statements
  dead-code injection puts around them.
- **The last `function ()` in that tested text stays.** uglify-js names the inner function, so the
  only match can sit in a dead branch that obfuscator.io injected (0.18.8 to 0.28.5, target
  browser-no-eval). `dead-code`, `inline-immediate-calls` and `default-parameters` leave such an
  inner function's last anonymous function without parameters as it is, and with it the dead branch
  around it. Everything else in the function is still cleaned, and so is that branch when another
  match remains. The recognised shape is the one of the item above. Not kept: the check's second
  pattern, `\+\+ *(?:[a-zA-Z_$][0-9a-zA-Z_$]*)`. When the only `++name` in the tested text sits in
  dead code, `dead-code` removes it and that test fails; no generated file is known where it does.
- **Known gap: a hand-written variant of that debug protection can still get the arrow.** Not
  recognised, in either lane: an outer function with no, two, rest or default parameters, or one
  that is a class method, an arrow or an `export function`; an inner
  function held in a variable or with two parameters; a `try` without a `catch`, or no `try`; a
  `try` inside an `if`, a block, a label or, under `--unsafe`, a `switch`; and an inner function
  returned through a variable, through `&&`, after the `try`, or from the `catch` or `finally`. The
  test then fails, and with obfuscator.io's own trap the output loops. In all these shapes the item
  above doesn't hold either: removing a dead branch that holds the only `function ()` in the tested
  text has the same effect. No generated file is known to
  have any of these shapes (1,521 debug-protection inputs from versions 0.18.8 to 5.11, checked by
  running).

## Destructuring

- **Array destructuring helpers.** `var t = _slicedToArray(x, n)` (Babel), `_sliced_to_array`
  (SWC) or `__read(x, n)` (TypeScript), followed directly by declarations `var a = t[i]` of the
  same kind, in increasing index order below `n`, that are the temporary's only references,
  become `var [a, , b] = x` with `n` slots (the trailing elisions step the iterator as far as the
  helper does). A read anywhere else, an assignment instead of a declaration, a default or a
  nested pattern keeps the helper call. The rewrite is Safe when `x` is an array literal or a
  string literal; otherwise it is an `--unsafe` rewrite:
  - Babel and SWC: **the value is iterable or an array read in index order** — the same
    assumption as `_toConsumableArray` above (an array is read by index, not iterated; a
    non-iterable with an `Arguments`, typed-array, `Map` or `Set` tag is copied, where
    destructuring throws), and an iterator's `return`, when called, returns an object.
  - TypeScript `__read`: **the value is iterable and its iterator's `next` and its results'
    `value` never throw** (`__read` returns a non-iterable unchanged, and closes the iterator
    after a throwing `next`; destructuring throws, and does not close).
- **Object rest helpers are kept**, with one note per kind and program: Babel and SWC
  `_objectWithoutProperties` and `_objectWithoutPropertiesLoose`, TypeScript `__rest` and
  esbuild `__objRest` copy with `[[Set]]` (an own `__proto__` key sets the prototype), list the
  keys before copying, return `{}` for `null`, and (the loose form) omit symbol keys; object rest
  does none of these.

## `for … of` loops

- **Babel's iterator helper becomes a `for … of` loop (`--unsafe` only).** `var it =
  _createForOfIteratorHelper(x)` directly before `try { for (it.s(); !(step = it.n()).done;) {
  … } } catch (err) { it.e(err); } finally { it.f(); }` becomes `for (… of x) { … }` when the
  helper is a known version (Babel 7.9 to 8, inline, `@babel/runtime`, Rollup-bundled and
  terser-minified copies), the call has exactly one argument (`allowArrayLike` keeps the
  helper), and `it`, `step` and `err` are used only there. A first loop statement `var v =
  step.value` (any declaration kind) or `v = step.value` becomes the head; otherwise, when the first
  statement that is not a `var`/`let` declaration without initialisers reads `step.value`
  before anything else that can run code (plain names and literals may be evaluated first, as
  in `(0, step.value)()`, `obj[step.value]` or `for (const x of step.value.list)`), `step`
  itself becomes the head's `const` binding and the read becomes `step`. A call of the read
  itself (`step.value()`, which passes `step` as `this`), `delete step.value` and a compound
  assignment to a property (`obj.p += step.value` reads `obj.p` first) keep the helper. A head binding whose name `x` mentions keeps the helper (it would
  read the binding in its dead zone). The declarations of `it` and of `step` (when it has no
  initialiser and sits in the same statement list) go; a label stays on the loop. Assumptions:
  - **Iterators follow the protocol.** They keep their `next` method (the helper reads `next`
    at every step, the loop once), `next()` returns an object and does not throw, the result's
    `value` read does not throw and runs no code that the loop body can observe (the loop reads
    `value` before the body starts, the helper form where the body reads it), and `return()`
    returns an object. The helper ignores what
    `return()` returns, where the loop throws a `TypeError` for a non-object; and it calls
    `return()` when `next()` or the `value` read throws after the first step, where the loop
    does not.
  - **An iterable value has `Symbol.iterator`.** The helper also walks an array, string,
    `Map`, `Set`, `arguments` or typed array (by its tag) that has no `Symbol.iterator` by
    index, and an object with only a `"@@iterator"` method; the loop throws a `TypeError` for
    them.
  - Witness: `tools/untranspile/features/for-of-exits.js` (every matrix cell), which counts
    `next` and `return` calls on early `break`, `return`, `throw`, `continue` to an outer label
    and a throwing body.
- **TypeScript's `__values` loop becomes a `for … of` loop too (`--unsafe` only).** `try { for
  (var it = __values(x), step = it.next(); !step.done; step = it.next()) { … } } catch (e_1_1)
  { e_1 = { error: e_1_1 }; } finally { try { if (step && !step.done && (_a = it.return))
  _a.call(it); } finally { if (e_1) throw e_1.error; } }` (also with `(e_1 = void 0,
  __values(x))`, as nested loops reset it), with `__values` identified (TypeScript and tslib copies),
  and `it`, `step`, `e_1`, `e_1_1` and `_a` used only there, takes the same heads
  as the Babel loop; init-free declarations of `e_1` and `_a` in the same statement list go.
  `e_1` must be declared by a `var` or `let` without initialiser (a parameter or a preset
  record keeps the code), and without the reset the `try` must sit in the function that
  declares `e_1` with no loop between them, so the record is empty whenever the loop starts.
  The same assumptions hold; for the second one, `__values` also walks any object with a
  numeric `length` that has no `Symbol.iterator`, which the loop rejects with a `TypeError`.
- **SWC's and Babel 6's inline iterator protocol becomes a `for … of` loop too (`--unsafe`
  only).** `var normal = true, failed = false, error = undefined; try { for (var it =
  x[Symbol.iterator](), step; !(normal = (step = it.next()).done); normal = true) { … } }
  catch (err) { failed = true; error = err; } finally { try { if (!normal && it.return != null)
  it.return(); } finally { if (failed) throw error; } }` (Babel 6 tests `it.return` for
  truthiness), with the three flags declared with those values in the same statement list and
  every name used only there, takes the same heads as the Babel loop; the flag declarations
  go. It needs no helper, but runs only once the program's built-ins are known (another helper
  was identified). The protocol assumption covers its differences (`next` read per step,
  `return()`'s result ignored, `return()` called after a throwing `value` read, Babel 6
  skipping a falsy non-callable `return`).
- **Babel's per-iteration closure around a helper loop is inlined first (`--unsafe` only).**
  When a body captures its loop bindings, Babel moves it into `var _loop = function () { … }`
  inside the `try` and the loop body becomes `_loop();`. When `_loop` is called only there,
  takes no parameters, and its body has no `return`, no function or class declaration and no
  `var` except at its top level (and, for a `function` rather than an arrow, no `this`,
  `arguments` or `new.target`), the body moves into the loop, its top-level `var`s become `let`
  (each iteration's block gets its own binding, as each call did). This needs every reference
  to such a `var` to come after its declaration, since `let` has a dead zone. The loop then
  converts as above. Babel's control-flow codes (`return 0`/`return 1`, `_ret`) keep the
  closure.
- **Babel's loose helper stays.** `_createForOfIteratorHelperLoose` never calls `return()`, so
  a loop left early does not close its iterator; a native loop does.

## `merge-member-declarations` (reference deobfuscator issue #30)

- Consecutive declarations `var a = e.x; var b = e["y"];` of the same kind, each with one
  binding and a non-optional static read of the same identifier `e`, become
  `var { x: a, "y": b } = e;` in every mode outside the conservative comparison mode. The pass runs last in the lexical
  stage, so the kinds are already the ones `var-to-let` chose. It is exact: `e` is a constant
  binding (never written, not redeclared), the reads keep their order, and destructuring reads
  the same keys in the same order and throws a `TypeError` for `null` or `undefined` as the reads
  do. A run stops at a repeated binding or a binding named `e`; `e` must not be a parameter or
  `var` of a function that reads `arguments` (the arguments object can rebind it between the
  reads), `e` must not be imported or be a `var`, `let`, `class` or function at the top of a
  script (the global object, another script or an indirect `eval` can replace those; a top-level
  `const` merges), and a program with a direct `eval` or `with` merges nothing.

## `inline-object-props`, variable-key reads

- **An unknown-key read keeps the map but not its static reads (`--unsafe` only).** Beyond
  the conservative comparison mode, the cleanup registration of `inline-object-props` classifies a computed read `O[k]` of
  a literal-valued map whose key is not a literal (rules in `deobfuscate.md`, "Outside the conservative comparison mode,
  `inline-object-props` reads through a computed key that is not a literal"). A key it cannot
  resolve, read in a value position, keeps the map's declaration; under `--unsafe` the map's
  static and resolved reads are still inlined, under the assumption that **no accessor the
  program installs on `Object.prototype` runs when the map is read with a key it does not own**
  (such a getter receives the map as `this` and could write it, or return it to code that then
  writes it, as in `O[k].a = 1`).
  `fixtures/behaviour/object-inherited-getter.js` is the witness. A key that is a constant local
  binding initialised to a string or numeric literal before the read resolves exactly and is
  inlined in the default mode.

## Classes

- **What becomes a class.** Babel's class shapes become a class expression in place of the
  helper call, so the binding keeps its `var` (its hoisting, and its global-object property at
  script level, are unchanged; the lexical stage then applies its own rules):
  `var C = function ([_super]) { function C(…) { _classCallCheck(this, C); … } [_inherits(C,
  _super);] return _createClass(C, [protos], [statics]); }([P])` and
  `_createClass(function C() { … }, [protos], [statics])` become `class C [extends P] { … }`.
  Every helper involved must be an identified version (`_classCallCheck`, `_createClass` with
  `_defineProperties`, `_inherits` with `_setPrototypeOf`, `_callSuper` with its parts, and
  `_defineProperty` or esbuild's `__publicField` for fields), including terser's copies with the
  single-use helpers inlined. The constructor and every method must be strict code (a
  `"use strict"` directive on the program, an enclosing function, the IIFE or the function
  itself, or module code), the class binding must never be written, and the IIFE must hold
  nothing but those statements. Property keys must be string or numeric literals or a
  `Symbol.*` member: anything else (a key that reads the class, a computed expression) keeps the
  class. An instance key `constructor` and a static `prototype`, `name`, `length`, `caller` or
  `arguments` keep it too. In sloppy code the IIFE's argument becomes the (strict) `extends`
  expression only when strictness cannot change it: identifiers, literals, member reads and
  calls of those; a function, arrow, class or direct `eval` there keeps the class.
- **Constructors.** `_classCallCheck` goes. A derived constructor's `_this = _callSuper(this, C,
  [args])` becomes `super(args)` (`arguments` is spread, and so is Babel's `[].concat(x)` when `x`
  is the rest parameter or a never-written local initialised with an array literal or
  `new Array(n)`; any other `x` gives `super(...[].concat(x))`), and every
  later `_this` becomes `this`; it may also stand first in a member read, a call or a declaration
  (`(_this = _callSuper(…)).x = 1` becomes `super(…); this.x = 1;`). The class is kept when
  `_this` is read before the super call or inside a nested `function`, when `this` is used
  directly anywhere but the two helper calls (a nested class's `extends` expression and computed
  keys count, they see the constructor's `this`), or when a constructor-level `return` returns
  anything but `_this`. A constructor that only forwards `arguments`, or a base constructor left
  empty with no parameters, is dropped (the default constructor does the same).
- **A parent called as a function keeps every class.** Babel 7.0–7.8 and Babel 6 constructors
  run their parent with `_possibleConstructorReturn(this, _getPrototypeOf(C).call(this, …))` (or
  `.call.apply(…)`, or `(C.__proto__ || Object.getPrototypeOf(C)).call(…)`), TypeScript's with
  `_super.call(this, …) || this`; a class there throws. When the program holds the first form, or
  the second on a parameter whose argument is not an undeclared global such as `Error`, no class
  of the program converts. `fixtures/untranspile/matrix/babel-7.0/ie11/class-extends.js` is the
  witness.
- **Fields.** The run of `_defineProperty(this, k, v)` / `__publicField(this, k, v)` calls that
  starts right after `_classCallCheck` (base) or right after `super(…)` (derived, plain
  assignment form only) becomes class fields `k = v`, in order; both sides define the property
  with `[[DefineOwnProperty]]`. A value that reads a parameter or local of the constructor,
  `arguments` or `new.target` ends the run, and so does a key that is not a literal or
  `Symbol.*` member. A base class moves fields only when its parameters are plain identifiers
  and nothing but declarations of `this` aliases or of uninitialised bindings precedes
  `_classCallCheck` (fields are initialised before the parameters and the body run). The alias
  (`var _this = this`) becomes `this` inside a moved value. Static fields stay after the class. An
  anonymous function, arrow or class moved into a field is wrapped as `f = (0, () => {})`, so its
  `name` stays `""` as it was when passed to the helper.
- **Super property helpers become `super`.** Inside a converted class, Babel's
  `_superPropGet(C, "k", this, flags)` (identified by structure with its `_get`,
  `_superPropBase` and `_getPrototypeOf`) becomes `super.k`, and with the call flag
  `_superPropGet(C, "k", this, 3)([a, ...b])` becomes `super.k(a, ...b)`. This applies only when
  `C` is the class's own name, the call sits in one of its methods (through arrows, not other
  functions), the method's `static` matches the prototype flag, and the argument list is an
  array literal without holes. Both forms read `k` from the prototype of `C.prototype` (or of
  `C`) with `this` as receiver, as `super` does from the method's home object, which is
  `C.prototype` (or `C`) for a class method. Calls in class fields, static blocks and object
  literals (`_superPropGet(_obj, …)`) stay.
- **Every class rewrite is `--unsafe` only**, under these assumptions:
  - **Methods and accessors are never constructed, and their `prototype` and `name` are never
    read.** A function in a `_createClass` descriptor is constructible and has a `prototype`; a
    method is not and has none. Its `name` is the function's own (`"value"`, `"get"`, `""` when
    minified, the key only when Babel named it), where a method's is its key.
    `fixtures/behaviour/class-method-constructed.js` and the `classes-identity` fixtures are the
    witnesses.
  - **A class constructor is only ever constructed** (`new`, `super`, `Reflect.construct`).
    `_classCallCheck` throws only when `this` is not already an instance, so
    `C.call(instance)` runs the constructor; a class throws.
    `fixtures/behaviour/class-called-with-instance.js` is the witness.
  - **A derived class's prototype keeps `constructor` pointing at the class, and `Reflect` is
    the built-in.** `_callSuper` constructs the parent with
    `Object.getPrototypeOf(this).constructor` as `new.target` (or through `[[Call]]` when
    `Reflect.construct` is missing); `super(…)` uses the real `new.target`.
    `fixtures/behaviour/class-new-target-constructor.js` is the witness.
- **SWC classes convert only when nothing reaches their `prototype` property.** SWC's
  `_create_class` and `_inherits` leave `prototype` writable, which a class does not. Under
  `--unsafe` an SWC class converts, by the rules above, when a whole-program fact gathered once
  per round shows that nothing writes or inspects that property. The class binding (the
  constructor inside the IIFE, and the variable the IIFE's result is stored in) may only be:
  - a call or `new` callee;
  - the object of a member read, or of a member write under a literal key other than `prototype`;
  - an operand of `typeof`, `void`, `==`, `===`, `instanceof` or `in`;
  - an argument the class helpers take: `_class_call_check`, `_create_class` with literal static
    keys, `_inherits` once as the child and freely as the parent, `_call_super`,
    `_get_prototype_of`, `_type_of`, or a field definer with a literal key;
  - an IIFE argument whose parameter follows the same rules.

  The fact follows the class value only out of `var X = function () { …; return C; }()` and
  `var X = _create_class(function C() { … }, …)`; an SWC class in any other position
  (`return _create_class(C, …)` in the IIFE, the direct form as an argument) is kept.

  Anything else keeps the class, with the note: a write or `delete` of `C.prototype` or
  `C["prototype"]`, a computed write `C[k] = v`, or `C` stored, returned, spread or passed to any
  other function (`Object.defineProperty`, `Object.getOwnPropertyDescriptors` and
  `Object.setPrototypeOf` included). Three program-wide signs keep every SWC class: a `prototype`
  write on anything but a plain binding (`this.prototype = …`, `x.constructor.prototype = …`), a
  `"prototype"` string passed to a call, and an object literal with a `prototype` key. The
  `hand/class-proto-*.js` fixtures are the witnesses, one per rule. **Still assumed:** no code
  that reaches the class through `this` or `.constructor` lists its property attributes
  (`Object.getOwnPropertyDescriptors`) or writes it under a computed key. SWC's helper-less form
  (`var C = function C() { _class_call_check(this, C); }`) is not rewritten.
- **TypeScript (tslib) classes are kept, with the same note**. tslib's `/** @class */
  (function (_super) { __extends(C, _super); function C() {…} C.prototype.m = function () {…};
  return C; }(P))` builds a plain function whose `prototype` stays writable, and a class's does
  not; nothing here proves the program never writes it (the binding is often script-global,
  where another script can). `__extends` is identified (`ts/classes.es5.js` and its minified
  copy), and while it is in the program `--unsafe` adds the note once. The helper-less base form
  is kept for the same reason. The prototype fact of the SWC bullet above is not enough here:
  there is no tslib class rewrite, and tslib assigns its methods (`C.prototype.m = function`), so
  they are enumerable where a class's methods are not.
- **esbuild native classes: `__publicField(this, k, v)` calls become fields**. In a
  native `class` (esbuild `es2015`–`es2019`, or Babel's `_defineProperty` in a native class),
  the run of field-definer calls that opens a base constructor, or that follows a leading
  `super(…)` statement in a derived one, becomes fields `k = v` with the rules of the "Fields"
  bullet above (literal or `Symbol.*` keys, values that read no constructor binding,
  `arguments` or `new.target`; a base constructor with plain parameters only, since fields run
  before the parameters bind). The fields go after any instance field the class already has
  (they are initialised in element order). A constructor left as `{}` (base) or
  `{ super(...arguments); }` (derived) with no parameters is dropped; one with parameters stays,
  so `C.length` does not change. Like every class rewrite it is `--unsafe` only. Witnesses:
  `fixtures/behaviour/class-native-param-order.js`, `class-native-body-first.js`,
  `class-native-field-order.js`, `class-native-ctor-length.js`.
- **Code the obfuscator moved out of strict mode stays.** game.js's bundle starts with
  `'use strict'`, but obfuscator.io puts statements before it, so the input is sloppy code and
  its classes are kept. Untwist's deobfuscation later removes those statements; the string then
  stays an inert expression statement, so the output is sloppy too (only the conservative comparison mode promotes it,
  as the reference deobfuscator does; see `deobfuscate.md`).

## Async functions and generators

- **Generators (tslib).** A function whose body is `return __generator(this, function (_a) {
  switch (_a.label) { … } })`, after only `var` declarations initialised with nothing, `this` or
  `arguments`, becomes a `function*` (TypeScript's `__generator`, SWC's `_ts_generator`; both
  identified by structure, minified copies included). The state machine is read case by case:
  `return [2, v]` returns, `[3, L]` jumps, `[4, v]` yields and resumes at the next case, whose
  first evaluated expression must be `_a.sent()`, `[5, __values(x)]` delegates (`yield* x`),
  `[7]` ends a `finally`, and `_a.trys.push([try, catch, finally, end])` opens a `try`. The
  cases are then structured (dominator-tree based, after Ramsey's "Beyond Relooper"): loops
  from back edges, `if`/`else` from branches, labelled `break`/`continue` where a jump crosses
  more than the innermost loop, and `try`/`catch`/`finally` from the try entries (a jump from
  inside a `try` back to its own first case re-enters the `try`, so it is kept); a caught
  error read as `e = _a.sent()` becomes `catch (e)` when `e` is used nowhere else. A machine
  whose control flow is irreducible, that jumps into the middle of a `try`, reads the state
  object any other way, declares bindings in a split block, or sits in a getter or setter is
  kept with one note per function (`fixtures/untranspile/hand/machine-irreducible.js`,
  `machine-guards.js`).
- **Async functions (tslib and esbuild).** `return __awaiter(this, void 0, void 0, function* ()
  { … })` (TypeScript, also after the `es5` generator above is restored) and esbuild's
  `return __async(this, null, function* () { … })` become an `async` function (or an `async`
  arrow) whose body is the generator's, with each of its own `yield` turned into `await`. The
  outer function's parameters must be plain identifiers (an async function rejects where the
  wrapper throws). The receiver may be something other than `this` (TypeScript's `_this` and
  the `void 0` of a module-level arrow, esbuild's `null`) only when the generator, its
  parameters included, does not use `this`. An outer function or arrow that binds `await` (or,
  for a generator, `yield`) keeps the helper, since the name is reserved in the result. When the wrapper forwards
  `arguments`, the generator's parameters replace the outer ones, which must be unread
  placeholders of the same count (`.length` stays). A generator binding whose name the outer
  function already binds, or a program that writes `Promise`, keeps the helper, with one note
  per function (`fixtures/untranspile/hand/async-guards.js`).
- **Every async and generator rewrite is `--unsafe` only**, under these assumptions:
  - **The program does not depend on how many microtask ticks an `await` or a resolution
    takes.** `__awaiter` adopts each awaited value with `new P(resolve => resolve(v)).then(…)`
    and esbuild with `Promise.resolve(v).then(…)`; native `await` and an async function's
    return take a different number of ticks, which interleaved async code can observe. The
    `async-identity` fixtures print such an order and are the witnesses (they are expected to
    diverge and are allowlisted, never pinned as equal).
  - **No code inspects a generator object's or a converted function's identity.** A tslib
    generator object is `Object.create(Iterator.prototype)` with own `next`, `throw` and
    `return`; a native one differs in its prototype chain, `Object.prototype.toString` and
    `instanceof`. The converted function itself is no longer constructible, and an async
    function has no `prototype` (`async-identity` prints `typeof one.prototype`).
  - **A `yield*` delegate is iterable.** `__values(x)` also walks an array-like `x` without
    `Symbol.iterator`; native `yield*` throws `TypeError` for it.
- **Reads that precede a resumption keep their order**. In `s = _a +
  _b.sent()` the machine reads `_a` after the generator resumes; `s = _a + (yield v)` would read
  it before. The value is written inline only when every read in front of it is a binding of the
  outer function that no closure captures, that the yielded operand neither reads nor writes, and
  that the outer function does not alias through `arguments`; such a binding can change only
  inside the generator. Otherwise the received value is bound first, `const _t = yield v;`, and
  the statement follows with `_t` in its place, so every read keeps the machine's order (the
  spread-around-`await` lowering of TypeScript and SWC takes this form;
  `fixtures/untranspile/hand/machine-resume-order.js`). Neither form needs an assumption.
- **Generators (Babel's inline regenerator, Babel 7.18 to 8).** A function declaration `g`
  whose body is `return _regenerator().w(function (_context) { while (1) switch (_context.n) {
  … } }, _marked)`, after only `var` declarations initialised with nothing, `this` or
  `arguments`, where `var _marked = _regenerator().m(g)` sits in the same statement list and
  `_marked` is read only there, becomes a `function*` and the `_marked` declaration goes.
  `_regenerator` and `_regeneratorDefine2` are identified by structure (inline and
  terser-minified copies). The cases are read like the tslib machine: `_context.n = L; return
  v` yields `v` and resumes at `L`, `_context.n = L; break` jumps, `return _context.a(2, v)`
  returns, a case without either falls into the next, and `_context.v` at the start of a resumed
  case is the received value; `return _context.d(_regeneratorValues(x), L)` delegates (`yield*
  x`, under the delegate assumption below). The try list (`.w(…, _marked, null, [[try, catch,
  finally, after]])`, read by the runtime from its first entry, so an inner region must be
  listed before the region that holds it; another order keeps the machine) gives the `try`
  regions (`_context.p = L` at a region's start, catch or
  finally is bookkeeping, `return _context.f(L)` ends a finally, the caught value is
  `_context.v`); a catch-only entry has no `after`, so its end is the one label the try body
  leaves to, kept only when the catch cases reach nothing outside it. A `finally` that the try
  or catch cases enter by a jump, a resumption or falling through (the normal completion of
  the `try`) keeps the machine, since the structurer's `finally` is entered by the region's
  exit, not by an edge. Babel 7.18 to 7.27's inline `_regeneratorRuntime()` (identified by
  structure) is read the same way from its classic protocol: `.mark(g)`/`.wrap(function g$
  (_context) { while (1) switch (_context.prev = _context.next) { case 0: … case "end": return
  _context.stop(); } }, _marked)`, numbered cases mapped in order, `_context.next = L`,
  `_context.sent`, `return _context.abrupt("return", v)`; its try lists, `_context.t0 =
  _context["catch"](L)`, `finish` and `delegateYield` keep the machine. Any other use of
  `_context`, `this` in the state function, `@babel/runtime`'s module copy or the global
  `regeneratorRuntime` keeps it too. The expression form `_regenerator().m(function _callee() { return
  _regenerator().w(…, _callee); })` becomes that `function*` in place, and a function whose
  body ends `return function* () { … }()` (Babel's form for a generator with default
  parameters) becomes the generator itself when the inner one has no parameters, uses no
  `this`, `arguments` or `new.target`, and binds no name the outer function binds. The rewrite
  is `--unsafe` only, under the generator assumptions above (a regenerator generator object is
  `Object.create(g.prototype)` with the runtime's `next`/`throw`/`return`; `_regenerator().m(g)`
  gives `g` the runtime's generator-function prototype).
- **Async functions (Babel's `_asyncToGenerator`, SWC's `_async_to_generator` with the same body).** Once the regenerator machine above (or any `function*`) is a
  `function*` (a machine in an expression, `_regenerator().m(function _callee() { return
  _regenerator().w(…, _callee); })`, becomes that `function*` in place), three wrappers become
  `async` functions, each yield turned into `await`: `return _asyncToGenerator(function* () {
  … })()` in a function (the generator uses neither `this` nor `arguments`, which Babel moved
  into `_this`/`_arguments`); the declaration pair `function f(_x) { return
  _f.apply(this, arguments); } function _f() { _f = _asyncToGenerator(function* (x) { … });
  return _f.apply(this, arguments); }`, where `_f` is used only there and `f`'s parameters are
  unread placeholders as many as the generator's `length`, which becomes `async function
  f(x) { … }`; and the arrow closure `(function () { var _ref = _asyncToGenerator(function* (k)
  { … }); return function add(_x) { return _ref.apply(this, arguments); }; })()`, which becomes
  `async function add(k) { … }` when the generator does not mention `add`. A generator that
  binds or reads `await` or delegates (`yield*`) keeps the wrapper, and a program that writes
  `Promise` keeps every one. Assumptions: the async ones above (microtask ticks, function
  identity: the old `f` was constructible).
- **game.js's generator helper is kept.** Its `__generator` is an older tslib copy that the
  obfuscator rewrote (arrow, inlined `step`), so it matches no known version and its three
  machines stay.
