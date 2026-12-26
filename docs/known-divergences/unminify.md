# Known divergences from the reference deobfuscator: Unminify

- `block-statements` leaves `IfStatement` alternates (the `else` branch) unwrapped when they are a bare `if`; wrapping them fought `merge-else-if` and prevented fixpoint convergence. Output: `else if` chains stay flat, as in the reference deobfuscator's final output.
- A brace-less `while (x) var a = (b(), c())` whose sequence gets hoisted keeps the hoisted statements inside a block instead of a bare body (a bare body cannot hold two statements).
- `remove-double-not` also strips `!!` in loop tests (`while (!!x)` → `while (x)`), which the reference deobfuscator leaves alone; the boolean context makes it semantics-preserving.
- `default-parameters` only rewrites `arguments[i]` for `i <= 256` (`MAX_PARAMETER_INDEX`); higher indices are left as written.
- In the conservative comparison mode only, `default-parameters` turns a TypeScript-style `if (b === void 0) { b = a + 1; }` guard, or a Babel `arguments` read, into a default parameter as the reference deobfuscator does, even when that changes the function's `length`: a default parameter ends the count, so `function (a, b) { if (b === void 0) … }` has `length` 2 and `function (a, b = a + 1)` has 1, and an argument read at a new index grows it. Without the conservative comparison mode (default and `--unsafe`) the pass refuses any rewrite whose result would have a different `length`. `fixtures/untranspile/ts/lexical.es5{,-iter}{,.min}.js`, `fixtures/untranspile/hand/default-parameters-length.js` and the TypeScript and loose Babel files under `fixtures/untranspile/params/` print it and are on `xtask/diff-behaviour-allowlist.txt` for the parity lane.
- **`default-parameters` refuses a guard whose default would run somewhere else or see other bindings as a parameter default.** In every mode: an arrow function, a body with a directive (`"use strict"` cannot follow a non-simple parameter list), `await` or `yield` in the default, a name another parameter already has, an occupied slot that is not the same binding, a default that reads a binding of the body's own scope or a later parameter, a duplicate parameter name, a body-level redeclaration of the name, a function declaration in a nested block of a sloppy function, an accessor, and a program with a direct `eval` or a `with` statement. By default (and in the conservative comparison mode) also a generator unless the default is a literal, and a sloppy function that still uses `arguments` other than `arguments.length` or an index past the parameters: a default parameter unlinks `arguments` from the parameters. `--unsafe` assumes **nothing reads a parameter back through `arguments`**. The reference deobfuscator rewrites all of these; several then throw a `SyntaxError` or read a different variable.
- `template-literals` (string concatenation → template literal) is classified `Safety::Unsafe` and off by default; enable it with `--unsafe`. This is the reason `fixtures/unminify/strings-templates.js` is on `xtask/diff-allowlist.txt`. The default lane still turns a `concat` call on a string literal or template receiver (`"a".concat(x, "b")`, which javascript-obfuscator 5.10 and later write for every template literal) back into a template, in `string-literal-in-template-literal`: `String.prototype.concat` converts each argument with ToString like a template does, so the two agree while the built-in scan finds `String.prototype.concat` unpatched (the pass asks it at its first candidate and rewrites in the round after it) and no argument runs later than it would. A template converts each value right after evaluating it, `concat` only after evaluating them all, so an argument whose conversion may run code (anything but a literal, a template, a unary, update or binary expression) may be followed only by literals; `"".concat(o, f())` stays. A spread argument and the conservative comparison mode keep the call too; `--unsafe` leaves it all to `template-literals`.
- Computed-key matching (`keys_match` in `crates/untwist-unminify/src/transpile_util.rs`) never treats a static key (`a.x`) as equal to a computed key (`a["x"]`), even when the literal value matches: `MemberKey::Static` and `MemberKey::Computed` are only ever compared within their own variant (`Static` vs `Static` by name, `Computed` vs `Computed` by structural content equality, so `a[x]` matches another `a[x]` with the same identifier but never matches `a.x` or `a["x"]`). The reference deobfuscator's `isEqual` is looser and treats `a.x` and `a["x"]` as the same key. Effect: `logical-assignments` and `nullish-coalescing-assignment` skip merging an assignment pair when one side uses dot access and the other uses a matching string-literal computed access, where the reference deobfuscator would merge them.
- **`nullish-coalescing`, `optional-chaining`, `logical-assignments` and `nullish-coalescing-assignment` merge a repeated operand only when reading it once is the same as reading it twice.** By default (and in the conservative comparison mode) the operand must be `this`, a literal or an identifier that resolves to a declared binding; a member target (`a.b ||= c`, `a[k] ??= c`) needs such an object and a static, literal or such-identifier key, and each identifier in it must hold still while the first read runs: the input evaluates `a` and `k` again after reading `a.b`, and a getter there can rebind them. So the binding is never written after its declaration, is not imported, is not a `var`, `let`, `class` or function at the top of a script (the global object, another script or an indirect `eval` can replace those), and is not a `var` or parameter of a function that reads `arguments`. `o.p != null ? o.p : d`, `o.p && o.p.q`, `window.x || (window.x = v)` and an operand that is an undeclared global stay as written: a getter, a proxy or a global-object accessor may run code, and it runs twice in the input and once in `o.p ?? d`. `--unsafe` also merges member chains free of calls, updates and assignments, under the assumption that **reading a property has no effect**. The temporary-variable forms transpilers emit (`(_a = o.p) !== null && _a !== void 0 ? _a : d`) read once and convert in every mode. The reference deobfuscator merges any structurally equal pair.
- `!!0` folds only to `!true` (never to `false`) to match the reference deobfuscator's output byte-for-byte; fixpoint iteration then folds the remainder where the reference deobfuscator's other passes do.
- `number-expressions` (constant folding of unary negation and binary arithmetic on numeric literals) never materialises `-0`, `NaN`, or `Infinity` as literals; those stay as the original expression, because `untwist_eval::fold::const_to_expression` returns `None` for non-finite values and `number-expressions` refuses to emit negative-zero literals.
- The printer (oxc_codegen) keeps parentheses around IIFEs (`(function(){})()`), which the reference deobfuscator's printer drops; semantically identical. `fixtures/reference/unpack/browserify-cocos2d.js` carries this divergence on `xtask/diff-allowlist.txt` (the `--no-unpack` differential), where the container IIFE with the paren difference is still present in the output. It is not on `xtask/diff-unpack-allowlist.txt`: once unpacked, that container IIFE is dissolved into `bundle.json` plus module files, and `diff_unpack` never inspects `deobfuscated.js`, so the fixture compares identical there.
- Lone-surrogate string literals (`"\ud800"`) are never merged, folded, or converted to template literals; the reference deobfuscator corrupts them. Untwist preserves them verbatim.
- `number-expressions` folds `**` only when the result is provably exact (an integer power at most 2^53, or one of the spec's NaN, zero and infinity cases), in default and in the conservative comparison mode. The reference deobfuscator folds every `**` with node's own operator, so `10 ** -5` stays as written here and becomes `0.000009999999999999999` there; both run the same.
- `sequence` does not move a comma update into the body of an empty-bodied `for` whose head declares with `let` or `const` when the update contains a function, arrow or class: moved there, it would run before the per-iteration copy and its closure would capture a different binding. The reference deobfuscator's `sequence.ts` moves it and changes what the program prints; Untwist keeps it in both modes. The update also stays when the closure is in the loop's test, and the leading parts of a `for-in`/`for-of` head or a `for (let …)` initialiser stay in place when they hold a function, arrow or class, since hoisting them would rebind the closure from the loop binding to an outer one. They also stay when they read any name the lexical head declares: such a read runs in the binding's dead zone and throws, and hoisted it would read the outer binding instead (`for (let x of (x, [1]))` throws in node and printed "no" after the hoist).
- `sequence` does not move the leading parts of a sequence out of an assignment's right-hand side when they can touch the target (in both modes). The reference deobfuscator's `sequence.ts` turns `T op= (a, b)` into `a; T op= b`, which runs `a` before the target is read: `x += (x = 5, 1)` gave 6 instead of 2, `o.k += (f(), 1)` with `f` writing `o.k` read the new value, and `o.k = (swap(), 5)` with `swap` reassigning `o` wrote to the new object. Untwist still moves `x = (a, b)` with an identifier target. Otherwise the moved part must not write any guarded name (a compound identifier target, a member base, a computed key identifier) by name, and if it can run code at all (a call, `new`, a tag, a getter or setter, a coercion, `yield`, `await`) each guarded name must be a local of the current function that no other function writes, in a function with no direct `eval` and outside any `with` in it. A compound member target also refuses any member write or code in the moved part, since that can reach the property through an alias. So `a.x = (b(), c())` keeps its sequence when `a` is global and hoists when `a` is an uncaptured local, which keeps every game.js pin.
- `sequence` keeps the function unnamed when it splits `var f = (a(), function () {})` or `f = (a(), class {})`: it writes `a(); var f = (0, function () {})`, since `a(); var f = function () {}` would name the function `f` where node names it `""`. This holds in the default lane with or without `--rename`, whatever the program reads: built-ins and hosts read `name` with no key in the program (`Error.prototype.toString.call(f)`, `crypto.subtle.generateKey(f, …)`, text handed to `document.write`), so no scan can decide that a program does not read it. `var f = (0, function () {})` itself stays whole. The leading parts run first either way, so the order is unchanged, and uglify's joined `dec = (rotate(arr), function (t) {...})` still splits into a rotator call and a decoder the string-array passes find (they read the declaration through the wrapper). `--unsafe` writes `var f = function () {}`. The parser drops parentheses, so an anonymous function, class or arrow assigned to a parenthesised name (`(f) = function () {}`, `(f) ??= class {}`, `[(f) = () => 0] = []`), which node leaves unnamed, is read as `f = (0, function () {})` and then follows the same rule. Every other rewrite that moves a value into a naming position (an identifier assignment or declarator, a default, a property value, a class field) goes through the same guard (`untwist_core::ast_util::naming_slot`, `Cx::unnamed_value` and `Cx::unnamed_in_slot`): an anonymous function, class or arrow that lands there from a place that gave it no name is written as `(0, function () {})`. This covers `dead-code` folding `f = true ? function () {} : 0` and `var g = 0 || class {}`, `default-parameters` rebuilding `var a = arguments.length > 0 && arguments[0] !== undefined ? arguments[0] : function () {}` as `function d(a = (0, function () {}))`, `merge-object-assignments` merging `o.p = function () {}` or `o[k] = function () {}` into `{ p: (0, function () {}) }` (the reference deobfuscator writes `{ p: function () {} }` and names it `p`), and `control-flow-object` folding `a["abc"] = function () {}` into its object literal (its call inlining sees through the wrapper). The other direction is guarded too: the temporary-variable forms of `nullish-coalescing`, `optional-chaining`, `logical-assignments` and `nullish-coalescing-assignment` are left as written when the temporary is assigned an anonymous function, class or arrow (`(_a = function () {}) !== null && _a !== void 0 ? _a : d` names it `_a`, and `function () {} ?? d` would not). Unpacking keeps names the same way: a factory parameter or collision rename writes `{ old: fn }.old` for an anonymous value and `let renamed = class old {}` for a class, and refuses the bundle when a function declaration or named expression would get another name, also for the renames made after detection (webpack's require shield, folded runtimes). `--unsafe` drops the wrapper and rewrites the temporary forms when the program has no `name` read the scan sees. The text of an engine error message is not a `name` read: `var C = true ? class {} : 0; C()` throws `Class constructors cannot be invoked without 'new'` in node and, after a fold that named the class, `Class constructor C cannot be invoked without 'new'`. Like a stack trace this is engine text; the error itself, its type and where it is thrown are the same.
- `json-parse` leaves `JSON.parse(text)` alone when `text` has an object key `__proto__` at any depth, in default and in the conservative comparison mode: the literal would set the prototype where `JSON.parse` makes an own property. The reference deobfuscator rewrites it and changes what the program prints.
- **The names `undefined`, `NaN` and `Infinity` count as their global values only when they
  provably are**. A reference must resolve to no binding (a parameter, `var`, `let`
  or `const` named `undefined` shadows it), must not sit inside a `with` statement, and the
  program must hold no direct `eval`; the check is `untwist_core::ast_util::global`. Passes that
  create the name check the same at the insertion point. Each refusal keeps the input as written,
  in default and in the conservative comparison mode, where the reference deobfuscator rewrites and changes what the program prints:
  `yoda` keeps `undefined === (undefined = 1)` (flipped, the write runs before the read);
  `nullish-coalescing`, `optional-chaining` and `default-parameters` do not treat a shadowed
  `undefined` as the undefined value (`a !== null && a !== undefined ? a : d` is not `a ?? d`
  there); `unwrap-comma-call` keeps `(undefined, g)()` when the prefix reads a lexical binding,
  which may throw in its temporal dead zone; `void-to-undefined` and `infinity` do not write
  `undefined`/`Infinity` inside a `with` statement or in a program with a direct `eval`. The same
  scope rule now covers `json-parse`'s `JSON` and `evaluate-globals`' `atob`, `unescape`,
  `decodeURI` and `decodeURIComponent`, which used to check declared bindings only.
- **`json-parse` and the array-callback arm of `remove-double-not` rely on built-ins the program has not replaced.**
  `JSON.parse("[1,2]")` is the literal only while `JSON.parse` is the built-in, and
  `xs.filter((v) => !!v)` may lose its `!!` only while `filter` (or `some`, `every`, `find`,
  `findIndex`, `findLast`, `findLastIndex`) coerces its callback's result. By default each asks
  the scan `untranspile` uses (`untwist_core::semantic::builtins`) at its first candidate and
  rewrites in the round after it, only when the program neither writes, deletes nor defines
  `JSON.parse` or one of those `Array.prototype` methods (also through a value such as
  `[].__proto__`, `x.constructor.prototype`, `Object.getPrototypeOf(x)`, `y.JSON` or `this[k]` in a
  non-strict function, whose `this` is the global object when it is called plainly), nor lets
  `JSON`, `Array`, `Array.prototype`, the global object or a prototype reached that way escape
  into a value, nor runs code from text (`Function(…)`, an indirect `eval`), in default and in the
  conservative comparison mode. `--unsafe` rewrites both without the scan, under the assumption
  that **built-ins are never replaced**. A `!!` in a test position (`if`, loops, `?:`, under `!`) is removed in every
  program, since no built-in is involved there. The reference deobfuscator rewrites all of
  these and changes what a program that patches the built-in prints.
- **`exponentiation` relies on `Math.pow` and on one plain operand.** `Math.pow(a, b)` (also
  `Math["pow"]` and a `const`/`var` copy of `Math.pow` declared before any code of its function or
  module runs and used only as a two-argument callee) becomes `a ** b` only when `a` or `b` is a
  number, string, boolean, `null`, template or a result that is never a BigInt (`+x`, `typeof x`, a
  comparison, `x >>> y`, arithmetic with such a side, a `Math` call or constant). Then a BigInt in
  the other operand throws a `TypeError` in both forms after the same coercions; only the engine
  text of the message differs. Two operands that may both be BigInts stay a call, since
  `Math.pow(2n, 3n)` throws and `2n ** 3n` does not. By default the rewrite is made only when the program names
  neither the global object (`globalThis`, `window`, `self`, `global`, `top`, `parent`, `frames`) nor
  a code runner (`eval`, `Function`, `Reflect`, a timer) and the built-in scan shows that no input
  replaces anything on `Math`; the name check keeps the scan, which costs a whole-program walk, off
  the many programs it would refuse anyway. `--unsafe` assumes `Math` is not replaced.
  `x = x ** e` and `o.p = o.p ** e` (with `o` a declared binding, not a global that an accessor
  could serve) then become `x **= e` and `o.p **= e`. A `Math` call counts as never a BigInt only
  for `Math`'s own functions (`Math.constructor` is `Object`). The alias must be preceded only by
  literal or function initialisers, and no rewrite is made in a program with a `with` statement or
  a direct `eval`, in either lane.
- **Babel's array loops become `for...of` only with `--unsafe`.** `for (var _i = 0, _a = s; _i <
  _a.length; _i++) { var v = _a[_i]; … }` and loose mode's `for (var _it =
  _createForOfIteratorHelperLoose(s), _step; !(_step = _it()).done;) { var v = _step.value; … }`
  skip the iterator's `return` on `break`, `return` and `throw`, which `for...of` calls. The rewrite
  is made only when `s` is a fresh array (`[…]`, `Object.keys/values/entries/getOwnPropertyNames`,
  `Array.from/of`, `Array(…)`, a literal string's `split`), or, for the helper, a literal string or a
  `new Map`/`new Set`, or a name declared earlier in the same statement list with such an array that
  is never written, handed to a call, or given a computed key that is not a number literal. The
  iterators of those values have no `return`, so the loops agree under the unsafe lane's premise that
  `Array.prototype[Symbol.iterator]` and the array iterator are the built-ins. Babel's `_loop`
  closure called alone from such a loop is inlined first. Values that may carry another iterator
  (parameters, calls, generators) keep the helper.
- Class members named `constructor` (and static members named `prototype`) and object properties named `__proto__` are never un-computed by `computed-properties`; doing so would change semantics or be a syntax error.
- **A computed key keeps its brackets where V8 would list it elsewhere without them.** V8 copies the
  spread of a literal that starts with one (`{...s, …}`) and then stores the plain members up to the
  next spread or computed key: a plain definition that a later plain one of the same key replaces is
  skipped, and accessors are stored last. So `{...s, ["a"]: 1, d: 1, ["a"]: 2}` lists `a, d` but
  `{...s, a: 1, d: 1, a: 2}` lists `d, a`, and `{...s, get ["a"]() {}, d: 1}` moves without a repeat.
  This follows V8 (seen in 12.4, 13.5, 13.6 and Chromium 156), not the spec, which lists both forms
  alike, as Firefox does. `computed-properties` compares V8's order with and without each pair of
  brackets and removes only those that change nothing. Literals that do not start with a spread, and
  those with no accessor and no repeated key, lose all of them. A literal past
  2^18 steps (members times computed keys), one met after the file has used 2^22 steps, or one with a
  key that has no readable name keeps them. `tools/key-order` checks the rule.
- **A negated `if` whose consequent is a lone nested `if` is inverted by default so the chain can
  merge.** `if (!c) { if (d) {…} else {…} } else {…}` becomes `if (c) {…} else if (d) {…} else {…}`.
  The reference deobfuscator merges only the else-branch form (`unminify/transforms/merge-else-if.ts`); its own open PR
  #166 adds this inversion, closing issue #165, and it is unmerged upstream. The inversion fires only
  for a `!`-unary test (not `!=`), only when an `else` exists, and only when the consequent is a block
  holding exactly one `if` — the shape the inversion unlocks. Inverting every negated `if` would be a
  readability opinion rather than an unminification. The conservative comparison mode leaves the form alone. Multi-level
  flattening needs no such arm in either mode: `exit_statement` is bottom-up inside the fixpoint
  driver, so an arbitrarily deep chain collapses in one traversal where the reference deobfuscator needs the PR.
- **A `let` the program never writes becomes `const` by default.** The reference deobfuscator has no such pass; its own
  open PR #172 adds one and is unmerged. Untwist's runs last in the unminify group so every other pass
  sees `let` as the input spelled it, is gated by the conservative comparison mode, and splits a mixed
  `let a = 1, b = 2; b = 3;` into `const a = 1; let b = 2;`. Three shapes are deliberately refused: a
  declarator with no initialiser, a `for`/`for-in`/`for-of` head, and a destructuring pattern — the
  pattern binds several symbols and would need a second rule for when the declarator as a whole is
  constant. A program with a direct `eval` or a `with` statement is refused whole, with one note: the
  scoping tables cannot see a write those make, and `let x = 1; eval("x = 2")` runs where the `const`
  form throws. A top-level `let` is kept when the program is not an ES module: a classic
  script's top-level `let` is a global lexical binding that indirect eval (`(0, eval)("x = 2")`), the
  `Function` constructor, string timers and any later script can write, none of which the scoping
  tables can see, so `let x = 1; (0, eval)("x = 2")` runs where the `const` form throws — this is
  the real reason behind #172's top-level skip. In a module the top level converts, since module
  scope is closed to outside code. Module-ness is decided by syntax evidence — an `import` or an
  `export` statement in the program body (`untwist_core::semantic::has_module_syntax`) — never by
  the parser's source type: `parse_program` is module-first and calls every strict-mode-clean
  script a module, which would open the hazard on nearly every browser script. A Node CommonJS
  module (whose top level is function-wrapped) and a browser script both lack that evidence, so
  the skip applies to both.
- **`(0, f)(args)` becomes `f(args)` by default, and `(0, obj.f)(args)` never does.** Bundlers emit the
  comma form to sever `this`: `obj.f(x)` passes `obj` as the receiver and `(0, obj.f)(x)` passes
  `undefined`, so unwrapping a member callee changes what the program does. An identifier, a
  function-expression or an arrow callee has no receiver either way, so the unwrap is exact. The dropped prefix
  must be pure by `ast_util::literal::is_pure_value` or be `void 0`/`undefined` by
  `ast_util::literal::is_undefined_like` — `(log(), f)(x)` keeps its call. `(0, eval)(s)` is also kept:
  it is an indirect eval, and `eval(s)` would be a direct one with access to the local scope. A
  program with a direct `eval` or a `with` statement is refused whole with one note, as
  `let-to-const` refuses it: an identifier resolved through a `with` object's environment record
  carries that object as its receiver, so inside the block `(0, f)()` and `f()` differ. The reference deobfuscator
  has neither form (issues #120 and #6 are both open), so the conservative comparison mode leaves every shape alone. This
  closes both issues with one pass: #120 asked for the narrow JSX-adjacent case and #6 for the general
  one, and the general one minus the member case is the sound rule.
- **`x != null ? x : y` becomes `x ?? y`, in every mode.** The loose test is the form terser
  rewrites the strict pair `x !== null && x !== undefined` into, so refusing it would lose most real
  cases. The two differ for one value only: `document.all` (an object with the `[[IsHTMLDDA]]` slot)
  is loosely equal to `null` but is not nullish, so `document.all != null ? document.all : g` gives
  `g` and `document.all ?? g` gives `document.all`. Untwist assumes no tested value is
  `document.all`; the strict pair carries no such assumption. TypeScript emits the strict pair for
  this reason, and Babel's loose mode emits `!= null` under the same assumption.
- **`(_a = x) == null ? void 0 : _a.y` becomes `x?.y`, in every mode.** esbuild and Babel's loose
  mode lower optional chains with the loose test (`x == null ? void 0 : x.y` for a repeatable `x`
  too). It differs from `x?.y` for `document.all` only, which `?.` reads through; the same
  assumption as `x != null ? x : y` above.
- **An engine message may spell a right-nested logical, a constant part of a computed key or a
  `for...of` source differently, in every lane.** V8 quotes the source of a value it complains about. The
  printer (oxc's code generator) drops the parentheses of a right-nested `||`, `&&` or `??`, so
  `u || (u || null)` is printed as `u || u || null`, which parses as `(u || u) || null`, and
  `var { q } = u || (u || null)` throws `Cannot destructure property 'q' of '(u || u || null)'`
  where the input said `'(u || (u || null))'`. `merge-strings`, `number-expressions`,
  `fold-literal-chains` and `sequence` fold a computed member key even where its text is quoted,
  since obfuscator.io's split strings put `"splic" + "e"` in nearly every method call:
  `o["splic" + "e"](1)` on an `o` without `splice` says `o.splice is not a function` where the
  input said `o[("splic" + "e")] is not a function`; a key that stays computed has its constant
  part folded too, so `o[z + ("a" + "b")]()` says `o[(z + "ab")]`. The same goes for a part that
  Untwist folds to a constant (`o[(function () { return 5 })()]`, `o[-1/0]`, and `o[atob("YQ==")]`
  under `--unsafe`). `sequence` still moves the leading parts of a
  `for...of` or `for await` source in front of the loop, since minifiers merge statements into that head
  (`for (const r of (t.e = null, n))`): a source that is not iterable then says `n is not
  iterable` where the input said `(t.e = null , n) is not iterable`. The error type and the point
  where it is thrown are unchanged; premise 15 in [guarantees](../guarantees.md) covers all three.
  The other unminify rewrites, constant folds elsewhere, `inline-object-props`,
  `merge-object-assignments` and `inline-immediate-calls` keep every position an engine message
  quotes, except the open gaps in the next entry.
- **Open gaps: eight rewrites still change the text an engine message quotes, in every lane.** No
  premise covers them; the error type and the point where it is thrown are unchanged.
  - `logical-assignments` writes `(t || (t = [])).push(x)` as `(t ||= []).push(x)`, so
    `[...t || (t = 5)]` says `t is not iterable` where the input said `(t || t) is not iterable`.
    Library matching reads the `||=` form: keeping the long form hides tslib's `__awaiter` and a
    core-js module in real bundles.
  - `unminify-booleans` writes `![]` as `false`, so `(![])()` says `false is not a function` where
    the input said `(![]) is not a function` (V8 itself reports `!0` as `true`). JSFuck builds
    nearly every key and receiver from `![]`, and keeping it there keeps that spelling in its output.
  - `unwrap-comma-call` writes `(0, f)(x)` as `f(x)`, so a callee that is not a function is quoted
    as `f` where the input's message quoted `(0 , f)`. Parcel writes every call between modules
    that way, and keeping the prefix also stops such a call from being folded under `--unsafe`.
  - `inline-wrappers` replaces a wrapper call where it is called or read from, so `id(1)()` says
    `1 is not a function` where the input said `id(...) is not a function`. Keeping those calls
    leaves the string decoder and its wrappers in the output.
  - The printer writes a sequence nested in a sequence flat, so `((a, b), c)()` is quoted as
    `(a , b , c)` where the input's message quoted `((a , b) , c)`.
  - V8 prints one `(intermediate value)` for each literal inside a called function or an object
    literal, so a rewrite inside that body changes how many the message repeats. Splitting
    `return a, b` or `var a = 1, b = 2` in a function that is called on the spot, and whose result
    is then called, adds one.
  - `dead-code` folds a settled conditional in the else branch of a conditional that is called, so
    `(u ? 1 : true ? w : 3)()` repeats `(intermediate value)` three times where the input's message
    repeated it five times. AfterPack nests its opaque tests that way, and keeping them hides its
    loop helpers in the default lane.
  - `function-to-arrow`: V8 counts the literals in a function inside a quoted array differently when
    the code around it is an arrow. In `f = function () { [function () { x; return 1 }].m() }` the
    message says `[(intermediate value)].m is not a function`; once `f` is an arrow it says
    `[(intermediate value)(intermediate value)].m is not a function`. 0.9.0 does the same.
- **A constant whose string or array method is called is folded, in every lane.**
  `("a" + "b").split("|")` becomes `"ab".split("|")` and `[1 + 2].map(f)` becomes `[3].map(f)`,
  as obfuscator.io's split strings and number expressions need. Only a program that replaces that
  `String.prototype`, `Array.prototype` or `RegExp.prototype` method with a non-function (or one
  whose result is of another kind) sees a different message text: `"ab".split is not a function`
  where the input said `("a" + "b").split is not a function`. Premise 16 in
  [guarantees](../guarantees.md) covers it.
