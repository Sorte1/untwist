# Changelog

All notable changes to this project are documented in this file. The format is based on
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project follows
[Semantic Versioning](https://semver.org/).

## [Unreleased]

### Fixed

TypeScript and esbuild helpers that were left in the output:

- `--unsafe`: `__assign`, `__spreadValues`, `__awaiter` and similar helpers are now also turned back into
  modern syntax when code runs before the helper's `var`, as long as that code cannot call the helper.
- Both lanes: a helper is recognised in the form bundlers write,
  `(undefined && undefined.__spreadArray) || function …`.

obfuscator.io output that did not decode fully:

- `--unsafe`: more files with two or more layers decode fully. Of the 63 files that still held obfuscator
  code in the test for 0.11.0, 32 now decode.
- `--unsafe`: a string decoder that keeps its cache and its flags under names that do not match (one name
  when it writes, another when it reads) now decodes. A second layer with `renameProperties` makes such
  decoders. Of the 63 files, 11 more decode.
- `--unsafe`: such a decoder now also decodes when its cache or its "only once" flag has the same name as the
  flag that says it is set up, and when the file holds debug protection, which runs code from a text. After
  decoding, every text the output gives to `Function`, `.constructor` or `eval` is read. If one is not known
  or could reach the decoder, the file is run again and the decoder stays.
- `--unsafe`: a decoder alias (`const d = p;`) declared after self-defending, domain lock or debug protection
  code now decodes when that code cannot call a function that reads the alias. A domain lock may look up
  properties of the global object by unknown keys, but it may not call, pass on or store a value it finds
  there. An object, array or class declared before the alias keeps it in place, since the protection could
  call a function that such a value holds. Of the 63 files, 1 more decodes.
- `--unsafe`: a decoder alias declared after the timer that starts debug protection
  (`v.setInterval(protection, 4000)`) now decodes too, unless the program declares its own `setInterval`.
  Of the 63 files, 3 more decode.
- `--unsafe`: assignments directly after an object's declaration (`let o = {}; o.a = 1; o.b = 2;`) are now
  folded into the object also when the variable gets another value elsewhere. Obfuscator tables that are
  later overwritten in dead code decode this way. This relies on `Object.prototype` not being patched, so
  the default lane still keeps such assignments.
- Both lanes: a decoder wrapper with an unused empty `var x;` in its body is now inlined.
- `--unsafe`: an obfuscator object that injected dead code still uses as a whole (`if (b) { … }`, `return b`)
  is now resolved also when the check that proves the code dead is hidden behind another such object. This
  is a guess that the finished output has to confirm. Of the 63 files, 1 more decodes.
- `--unsafe`: a read of an obfuscator object under a key that is not decoded yet (`f[decode(0)]`) no longer
  keeps the rest of the file encoded. When a guess about such an object turns out wrong, the file is run
  again without it. Of the 63 files, 3 more decode.
- A name for a string decoder (`const d = p`) that stands after the rotator of another string array is now
  resolved, in both lanes, when nothing that runs before it can read the name. Of the 63 files, 1 more
  decodes under `--unsafe`.

Output that did not run like the input, both lanes:

- An obfuscator object that is changed through a method every object has now stays. `f.valueOf().add = …`,
  `f.__defineGetter__('add', …)` and a method the program itself puts on `Object.prototype` can all change
  `f`, but the output still used the first value of `f.add`. 0.11.0 gives this wrong output.
- A call of a small helper that reads a table is no longer replaced by its result when the program puts a
  getter on `Object.prototype` or `Array.prototype` that can hand out the table. 0.11.0 replaces the call
  with the old result also when the table was changed that way.
- Unpacking a webpack bundle could turn a module into an ES module although another module reads a key it
  does not export. The namespace of an ES module inherits nothing, so a value the program had put on
  `Object.prototype` under that key was lost. Such a module now stays CommonJS.
- A function can be called before a `const`, `let` or `var` that it reads has its value. The output could
  print the later value there, where the input throws an error or reads `undefined`. This happened when
  the function and the variable are in different cases of a `switch`, when the function has a label
  (`x: function f() {}`), and when it is exported.
- A string decoder that declares its own `undefined`, as a variable or a parameter, and compares its state
  with it is no longer decoded. Its result can depend on which call runs first, and the output printed a
  string where the input throws a `TypeError`.
- A write to a `const` that holds the string decoder (`const v = decoder; try { v = 1 } catch (e) {}`)
  now throws its `TypeError` again. Before, the output wrote to the decoder itself, so the error was lost
  and later calls of the decoder could fail.
- A write to a `const` throws a `TypeError`, and the output now still throws it where the
  `const` holds an object literal, is passed to a string decoder, or is the counter or result variable of
  obfuscator code that Untwist removes. Before, the declaration was removed and the write with it, or the
  write was left without its declaration. The string decoder's calls are still decoded.
- In an ES module that imports another file, a helper `var` such as `__spreadArray` stays when an exported
  function uses it. With a circular import the other file can call that function before the helper has its
  value, and the output returned a result where the input throws a `TypeError`.
- In an ES module, a plain string array (`var words = [...]`) that a function reads for an exported function
  stays in the default lane when an `import` or `export ... from` stands below it. Imported files run first
  wherever the `import` stands, so with a circular import the function can be called before the array has its
  value; the output returned a string where the input throws a `TypeError`.
- js-confuser: when control-flow flattening is undone, only the obfuscator's own tables leave the `var`
  that declares them. Before, the whole `var` was removed: another variable declared in it was lost, with
  any call in its value, and `--unsafe` could remove the string table while an edited helper still read it,
  so the output threw a `ReferenceError`. The flattening is also kept when code in that same `var` can run
  it before the tables have their values.
- An assignment in a default value of a destructuring assignment, as in `({ q = (x = 6) } = o)`, only runs when
  `o.q` is `undefined`. A variable passed to the string decoder is no longer replaced by the value of such an
  assignment.
- A function in strict code that is handed on as such a default value, as in `({ q = callback } = o)`, can be called
  with the global object as `this`. Untwist now takes this into account before it trusts that the program does
  not replace built-in functions.
- A check that compares a hash of a function's text with a stored value could fail on the output, which then ran
  forever or stopped early. js-confuser's `lock.integrity` did so with control flow flattening, string splitting or
  concealing and the presets `low`, `medium` and `high`. When such a check stays and the output would change that
  text, the input is now passed through unchanged, with a note. Checks of another make are found only in the forms
  the printer's notes describe (`docs/known-divergences/codegen.md`).
- js-confuser's `lock.integrity` check is now also removed when control flow flattening changed its spare copy of
  `Math.imul`, where nothing else can run or see that copy, and when string splitting, encoding or concealing hid
  its names and Untwist decodes them.
- The default lane now keeps js-confuser's `lock.integrity` check when the function it guards is used other than
  called, since `Object.keys(f)` or `f["ke" + "y"]` can reach the property the check stores its hash in.
- A string decoder that does something else besides decoding, only when it is called for one certain string (it freezes
  or changes a built-in, or runs code from text), is now kept with its calls. Before, that effect could be lost when
  only the rotator makes this call. Ordinary obfuscator.io decoders are decoded as before.
- Default lane: a string decoder that runs a regular expression is now kept when the output names `RegExp.$1`,
  `RegExp.lastMatch` or another of these statics and may read it. Before, that read gave another value than in the
  input. A read whose name is built while the program runs can still be missed
  ([details](docs/known-divergences/deobfuscate.md)).

Output that did not run like the input, `--unsafe`:

- The same is fixed for a `const` that a lowered `for...of` loop uses as a flag, for a transpiler helper
  such as `__assign` that assigns itself, and for a string decoder whose `atob` polyfill writes to a `const`.
- An assignment inside a branch to a wrapper function or to an object of obfuscator code is kept
  when a variable outside has the same name. Before, the declaration was removed, the assignment then went to
  the outer variable, and both could disappear although the assignment runs.
- In an ES module that imports another file, an object, an array or a control-flow object that an exported
  function reads is no longer replaced by its values, and a variable passed to the string decoder stays.
  With a circular import the other file can call that function before the variable has its value, and the
  output returned a result where the input throws an error. Strings are still decoded.
- The start code of a base64 or RC4 string decoder that sets up `atob` is no longer removed when the
  program has its own variable or parameter `Function` there. The output lost the call of that function.
- A variable passed to the string decoder is no longer replaced by a value from an assignment that may not
  run, as in `x = 5; c && (x = 6); decode(x)`. Before, the output printed the string for 6 also when `c`
  is false.
- A call to a wrapper around the string decoder now stays when removing it could change the result: when the
  wrapper has two parameters with the same name, or a default or rest parameter, when an argument assigns to
  a name that does not take the value (`w(1, NaN = 6)`), and when an argument uses `in` or `instanceof`. A function
  that is called where it is written is also kept when an argument reads a name that may not exist.
- A variable passed to the string decoder is no longer replaced by its first value when code text can write to
  it, as in `var k = 1; (0, eval)('k = 2'); decode(k)`.
- A file that itself declares `__STRING_ARRAY__` or `__DECODE_0__`, names that Untwist uses, is no longer decoded.

Output that did not run like the input, default lane:

- A string decoder that only its own rotator calls is no longer removed when that changes what
  the program does. Before, a counter or `console.log` inside the decoder was lost, and a program whose rotator
  never reaches its checksum ended instead of looping. The string array, its decoders and the rotator now stay
  in the output in these cases, and `--report` says why. Ordinary obfuscator.io decoders are removed as before.
  `--unsafe` now keeps them too when a decoder has such an effect. It still assumes that a rotator ends.
  A file with many such rotators that never end keeps the ones left when a shared step budget is spent.

Documentation:

- The docs now state an `--unsafe` premise that decoding already relied on: no other module calls an
  exported function of an obfuscated module before that module's own top-level code has finished, which a
  circular import can do. It covers only the string decoder with its wrappers and aliases, the string array
  and its rotator, and ordinary code of the same shape.

## [0.11.0] - 2026-12-27

This release makes output more reliable. More layered obfuscator.io files decode fully, several kinds
of output no longer hang, and the default lane sees more ways to replace a built-in. There are no new
options and no changes to the API.

In a test on 7,732 generated obfuscator.io files shortly before the release, no output printed anything
that is not in the original program's text. Not all of them decode: 63 outputs still hold obfuscator code
under `--unsafe`, and in some of those it still switches the console off, so they print only part of the
text or nothing. Most outputs in the default lane keep such code too, because that lane only removes what
it can prove safe to remove.

### Fixed

obfuscator.io output that did not decode fully:

- `--unsafe`: more files with two or more layers decode fully: when an inner layer's rotator or decoder
  calls an alias of an outer layer's decoder, when a control-flow object is written or used in a branch
  that never runs, and when the last cleanup uncovers another string array. Before, such output stayed
  partly encoded and could print only part of the source's lines.
- Both lanes: a debug protection or self-defending block is recognised when its constants are written as
  sums or joined text (`1-1` for `0`, `'lo'+'g'` for `'log'`), as `numbersToExpressions` and
  `splitStrings` write them. A block with other constants than the obfuscator's is still kept.

obfuscator.io output that did not run like the input, both lanes:

- The output no longer hangs when a self-defending check is nested deeply in injected dead code, was
  minified with uglify-js, or holds a number like `1e999`.
- A debug protection that stays in the output no longer loops because a function inside it became an
  arrow function or because dead code inside it was removed.
- The check that the string decoder makes on its own line breaks now gives the same result as in the
  input, so the output no longer prints lines that the input does not print. The other side of this: if
  the input hangs or fails in that check, the output now does so too, where it could end quietly before.

Key order and infinite numbers, both lanes unless noted:

- Removing the brackets of a computed key no longer changes the order of an object's keys in Chrome and
  Node. In an object that starts with a spread, V8 lists `{ ...s, ["a"]: 1, d: 1, ["a"]: 2 }` and
  `{ ...s, a: 1, d: 1, a: 2 }` in different orders, and the same goes for getters and setters. The
  brackets now stay where they matter, and in objects too large to check.
- A compiled object spread keeps its key order when it becomes `{ ...s }` again, which mostly happens
  under `--unsafe`. `__assign(__assign({}, s), { a: 1, d: 1, a: 2 })` becomes
  `{ ...s, ["a"]: 1, d: 1, a: 2 }`, and the call stays where no brackets give the right order. It also
  stays when a getter would be joined with a setter that the helper replaces.
- A number too large for JavaScript, such as `1e999`, is still infinite in the output when a direct `eval`
  in the same function declares a variable called `Infinity`. It is printed as `1 / 0` there and as
  `Infinity` everywhere else.
- An object key like `1e999` is printed as `Infinity`, not `[Infinity]`. The brackets read a variable of
  that name if there was one, and could change the key order.

Built-ins replaced by the program, default lane. Before, calls such as `JSON.parse("...")` could be folded
with the original built-in although the program had replaced it:

- Through a window that one script of a run keeps (`var w = document.defaultView;`) and another script, or
  a function that gets it as an argument, writes to.
- Through a window taken from an event's `composedPath()` (`e.composedPath().pop()`, a `forEach`
  callback), or one that destructuring puts into an undeclared name or a property
  (`({ defaultView: last } = document)`).
- With `Object.assign(w, { JSON: v })` or `Object.defineProperties` on an object whose origin is unknown.
  This also works when the call is written as `(0, Object.assign)(...)`, when `Object.assign` or the
  source object is held in a variable, and when the source is spread.
- Under a key held in a constant of the same script (`const k = "JSON"; w[k] = v`), also with
  `Object.defineProperty` and `Reflect.set`.
- After the program replaced `Object` or `Reflect` itself, so that a later `Object.assign` may not be the
  real one.

### Changed

- Because of the last group, the default lane leaves some calls unfolded that it folded before, mostly in
  runs with several scripts. If it can tell which built-ins are replaced, only folds that need those
  stop. If it cannot, all folds of built-ins in the affected scripts stop. `--unsafe` assumes unpatched
  built-ins, as before. `docs/known-divergences/layers.md` has the exact rules.
- Speed is about the same as in 0.10.1. On five Krunker versions, native runs take between 0.6% fewer and
  0.2% more instructions, and the playground's wasm at most 0.6% more. Krunker 10.0.7 takes 1.6% fewer
  in wasm under `--unsafe`. The wasm file is about 1% larger.
- The nightly tests cover more obfuscator options and the generated 5 MB bundles, and fail when a tool
  they need is missing.

### Known gaps

- obfuscator.io:
  - Some files with three layers still do not decode fully. Under `--unsafe`, dead code that calls a
    control-flow object can keep part of a file encoded; one test file decodes less than with 0.10.1.
  - Default lane: a few files that read `x['constructor']` with a quoted key stay mostly encoded (5 of
    5,536 generated files). Running Untwist again on the output decodes them.
  - Default lane: output that keeps debug protection inside its string decoder can run about twice as long
    as the input (2 of 5,536 generated files). It prints the same.
  - `--unsafe`: when several layers disable the console and one of them does not decode, the output can
    still print only part of the source's lines.
  - `--unsafe`: an input from version 0.18.8 that fails its own self-defending check can loop instead of
    ending with a stack overflow.
- Default lane: a built-in replaced through a window from `e.path`, `e.detail`, `e.relatedTarget` or an
  unknown function (`getW()[k] = v`) is still not seen when the key is not known.
- The gaps listed for 0.10.0 still apply, except where an entry above says otherwise.

## [0.10.1] - 2026-12-25

### Fixed

- `cargo install untwist-cli` builds again. Without `--locked` it picked a newer `rmcp-macros` than
  the pinned `rmcp` works with and stopped with "cannot find function `reject_cursor`". A nightly job
  now builds the CLI with the newest allowed dependencies.

## [0.10.0] - 2026-12-25

This release is about AfterPack, runs with several scripts, and Closure Compiler output. Measured
over the test matrices, where a fixture counts only when its output prints the same as the original
and nothing of the obfuscator or compiler is left:

| | Fixtures | Default lane | `--unsafe` |
| --- | --- | --- | --- |
| AfterPack 1.2.2, presets | 32 | 15 -> 22 | 23 -> 32 |
| AfterPack 1.2.2, each setting changed (new) | 190 | 103 | 172 |
| Closure Compiler (42 fixtures in 0.9.0) | 50 | 5 -> 5 | 42 -> 45 |
| js-confuser 2.1.3 | 759 | 546 -> 587 | 669 -> 669 |

Native runs are a little faster: Krunker 10.0.7 takes 4.4% fewer instructions than with 0.9.0 in the
default lane and 2.8% fewer under `--unsafe`. The four older Krunker samples are between 2.8% fewer
and 1.0% more.

In the playground, a run that also names libraries takes about half the time and downloads less.
Krunker 10.0.7 went from 39.6 s to 21.7 s in the default lane and from 52.7 s to 26.0 s under
`--unsafe`. These are median times in Node on a busy machine, without the download, against the
playground just before the change. The library data it loads went from 17.4 MB to 9.2 MB and from
22.6 MB to 15.5 MB.

### Added

- AfterPack:
  - Loop helpers become loops again when their markers, sentinels or step arguments are wrapped as
    literals (`[v][0]`, `((p) => ({}))(0)`, `true ? x : n`), when their calls go through
    `true ? step : n` or `(0, helper)`, when they return from the surrounding function, and when
    a function created later calls them.
  - State machines that branch, throw or leave the loop early are unflattened. One that would need
    code written twice is kept.
  - ES module output: the run-once init function is inlined where the module calls it (only when
    every import is a `node:` built-in, so no import can call an export first), counter steps at the
    top level go, and the opaque key and the top-level string decoders are resolved.
  - Strings decode in more envelope shapes: a global-object argument, a wrapper callee or text
    behind a literal test or a one-element array pick, unused or missing decoders, a counter
    declared after the opaque key, a sorting decoder, and output with string encoding switched off.
  - The default lane decodes and folds much more. The built-in scan reads a global built-in under a
    constant key, a fresh symbol key and an instance-check key as what they name, the opaque folds
    use the same proof as the string decoders, and a script that never hands out the global object
    keeps its built-ins even when its methods write through `this`. The last rule holds for runs with
    one input and is also what js-confuser output gains from.
  - `--unsafe` also folds AfterPack's opaque tests and copy chains where an engine message quotes
    them. The same error is thrown at the same point; only the quoted text can differ. This is a new
    premise, see `docs/guarantees.md`.
- Closure Compiler, `--unsafe`: generators and async functions whose loops `break` or `continue` out
  of a `try` with a `finally` are restored, in `SIMPLE` and `ADVANCED` output, and so is a loop whose
  `try` block is the last thing in its body. Helpers that only a removed polyfill read go with it.
- Closure Compiler, default lane: `t[Symbol.iterator] = function ...` directly after `var t = {...}`
  moves into the object literal when `Object` and `Symbol` are provably unwritten, an unread
  `$jscomp` runtime is removed from CommonJS and module inputs, and more array destructuring and
  loops are restored. A classic script keeps the runtime, because another script can read it.
- A note, `UNTRANSPILE_CLOSURE_SHARED`, says which other input of a run is the reason a Closure
  runtime was kept.
- obfuscator.io: more layered output decodes fully under `--unsafe`. An object literal of plain
  strings and numbers that names a key twice is read with its last value (both lanes), an object
  alias that is only ever called no longer keeps its object, and another round runs when removing a
  protection leaves control-flow objects behind.

### Changed

- The npm package's wasm module is built with unwinding panics (see Fixed). It uses wasm exception
  handling, so it needs Node 18, Chrome 95, Firefox 100 or Safari 15.2 or newer, and that makes it
  about 4% larger. Building it now needs the `rust-src` component.
- Playground: library data is loaded while the run needs it, instead of scanning the input, running,
  scanning the output and often running again. This needs a cross-origin isolated page; other pages
  keep the old way. An input can also need more data than before: one sample whose run ends in a
  refusal loads 6.1 MB instead of 5.4 MB under `--unsafe`.
- Playground: the output appears before the hint about splitting the bundle is computed. On Krunker
  10.0.7 it is ready after 2.6% fewer instructions in the default lane and 6.6% fewer under
  `--unsafe`. The hint follows a moment later, so the total work is the same.
- Playground: the output is no longer parsed a second time to find its libraries.
- The wasm module compares memory eight bytes at a time (0.6% fewer instructions on Krunker 10.0.7).
- The playground now needs Chrome 95, Firefox 100 or Safari 16.4 or newer (before, Chrome 91 and
  Firefox 89), because its wasm uses exception handling too. That costs 1.9% more instructions on
  Krunker 10.0.7 in the default lane and 2.3% more under `--unsafe`, and about 4% in size.
- With several scripts in one run, some cleanup is given up to stay correct: see Fixed and Known gaps.

### Fixed

Several scripts in one run (runs with one input are not affected):

- The default lane counts a top-level `let`, `const` or `class` as reachable from the other scripts, as
  `var` and `function` already were, also when it only names the global object (`const H =
  globalThis;`). Before, a built-in replaced through one of them in another script
  (`Object.assign(H, { JSON: ... })`) could leave folded calls to the old built-in in the output.
- `fold-literal-chains` keeps its calls when an input hands a built-in to another script
  (`const p = String.prototype;`).
- Closure Compiler polyfills and helpers stay, in both lanes, when another script declares, writes or
  may patch a built-in they stand for (`var Promise = undefined;`) or names the runtime anywhere
  (`$jscomp.global = {}`, `w["$jscomp"]`). Before, the output could throw where the input ran.

Wrong output:

- A write that reaches a built-in through an optional chain counts as a write: `delete
  String.prototype?.concat` and `(Object?.defineProperty)(String.prototype, "concat", ...)` no longer
  let `"a".concat("b")` fold in the default lane. `--unsafe` assumes unpatched built-ins, as before.
- Default lane: a method replaced on a prototype that the program reaches with `getPrototypeOf` through
  an `Object` or `Reflect` read off any value counts as a write:
  `document.defaultView.Object.getPrototypeOf("").concat = f;` no longer lets `"a".concat("b")` fold.
  In return, calls stay in a program that writes under an unknown key (`o[k] = v`) and also hands on
  such an `Object` or the result of a call on it (`return w.Object.keys(w);`).
- A variable that changes without an assignment no longer counts as constant: a second `var`, a
  `for...in` or `for...of` head, destructuring, or a function in a block. Under `--unsafe` a string
  decoder call was decoded with the initial value of a `for (var k = 1 in ...)` head, and AfterPack's
  wrapper parameter for the global object was read as its first value in both lanes.
- Closure Compiler output, default lane: polyfill registrations stay when a script declares a
  built-in's name (`function Map() {}`), and polyfills and `$jscomp.global` stay when the program may
  have replaced the runtime or `globalThis` (`globalThis.$jscomp = ...`, `this.globalThis = ...`).
- Closure Compiler output: a second declaration of `$jscomp` is no longer taken for the compiler's
  runtime.
- JSX keeps the parentheses its place needs, so the printed program parses again. JSX before `<`, as
  an object, callee, template tag or parent class, and a comma expression inside JSX braces were
  printed without them (`<b /> < c`, `<b a={a, d} />`), also for JSX that `--unsafe` rebuilds.
- `--modern` matches library code again after each of its own edit rounds, so the playground and the
  CLI no longer print different code for the same input.
- `delete void 0` stays `true`; the constant was turned into a name.

Error messages: an engine `TypeError` quotes the source of the value it complains about, so a rewrite
there changes a message the program can print. The output now keeps that text in most places, in both
lanes:

- A callee, `new` target, tag, spread or iterated value, or a destructured initialiser, for example
  `(void 0)()`, `("a" + "b").c()`, `(1, 2)()`, `(1 == u)()`, `({ a: 1 }).a()`, `[...v.a]` and
  `var { q } = (u, F())`; also inside statements another pass built (`u || v.a()`).
- An arrow constructed with `new`, or whose result a message quotes, keeps its expression body
  (`new ((a) => (a, 5))(1)`).
- The deliberate exceptions are premises 15 and 16 in `docs/guarantees.md`: a constant part
  of a computed member key still folds, a `for...of` source still splits, right-nested logicals lose
  their parentheses, and a constant whose string or array method is called still folds. The remaining
  gaps are listed in `docs/known-divergences/unminify.md`.

WebAssembly:

- A panic inside a pass is now caught and reported as `PANICKED` with the rest of the run kept, as in
  the CLI. Before, it ended the whole run in the npm package, and the playground ran again with the
  input refused.

Playground:

- A failed request while the page starts no longer leaves Run disabled until a reload. The engine is
  tried up to four times; if that fails too, the page says so and offers "Try again", which keeps the
  code in the editor. An engine that fails between two runs is replaced.
- Firefox: a reload during the first visit no longer sticks at "Loading engine".
- When library data can't be loaded, the run still finishes, says what was missing and offers to run
  again. Every wait for library data has a time limit.
- Completions after a dot, parameter hints and hover cards near the end of a large file wait for the
  editor to finish parsing instead of staying empty.
- A dot typed right after pasting lists the properties of your own objects, not only those of
  built-ins.
- Chromium browsers: text typed while an editor scrolls, for example at the end of a long line, keeps
  its order.
- The header buttons no longer move when the GitHub star count arrives, which could make a click miss
  or start a run. "Turn on and run again" in the libraries panel no longer loses a click made while
  the library list is loading.

### Known gaps

- Obfuscators:
  - AfterPack: 87 of 190 option fixtures keep machinery in the default lane and 18 under `--unsafe`
    (10 of 32 and none in the preset matrix). Under `--unsafe`, 4 of the 5 ES module fixtures keep some
    loop helpers or opaque reads, and module-mode output of a classic script keeps its top-level
    envelope.
  - obfuscator.io: some output with three layers still keeps string arrays, decoder calls or
    protections under `--unsafe`, for example when a decoder is passed around as a value or calls
    another decoder through an alias. Now and then only the default lane keeps them. The output runs
    like the input.
  - obfuscator.io, `--unsafe`: some files with two or more layers that disable the console stay partly
    encoded and keep the console protection. One cause is code that rotates the string array and also
    reads or writes something else, because its effect is then not proven. The output of such a file can
    also print only part of the source's lines, where the input prints fewer: one layer's console
    protection is removed and another's stays. 0.9.0 does the same.
  - obfuscator.io, both lanes: in some files with two or more layers that each disable the console,
    the output prints lines that the input does not print, but not all the lines of the source. The
    obfuscator checks whether one of its functions is still written on one line. The output writes that
    function on several lines, so the check skips the code that holds one layer's console protection,
    and the console goes silent later than in the input. 0.9.0 does the same.
  - obfuscator.io, default lane: the output can hang before it prints anything, where the input prints
    its lines. The self-defending protection runs a slow regular expression on the text of one of its
    own functions. That function is normally printed on one line, or the input is passed through
    unchanged, but both can miss it when injected dead code nests it more than four levels deep.
    This happened in 4 of the 1,112 generated files of one sweep, all with three layers, and 0.9.0 hangs
    on the same four. `--unsafe` decodes all four; use it if the input meets its premises.
  - obfuscator.io, every lane: a self-defending check minified with uglify-js can make the output loop,
    because the function the check reads is printed on several lines. No note warns about it. It was
    found in three generated files (javascript-obfuscator 0.28.5, 1.12.1 and 2.9.6). 0.9.0 does the
    same. No Untwist option avoids it; to run such an output, print it on one line with a minifier such
    as terser first.
  - `--unsafe`: a string decoder alias that a function in a block replaces (`var d = decoder; { function
    d() {} }`) is still read as the decoder, so its calls can decode to the wrong string. The default
    lane is not affected. 0.9.0 does the same.
  - obfuscator.io, both lanes: an input whose string decoder fails its own check of its source text, for
    example because the file was reformatted over several lines, fills the memory until it fails, while
    the output can pass that check and finish. 0.9.0 does the same.
  - obfuscator.io, both lanes: a program whose debug protection is left in place can loop forever before
    it has printed all its lines, and so print less than the input. Functions inside that protection are
    rewritten as arrow functions, and its check of its own source text then fails. In generated files we
    have seen this only with `--unsafe`; in the default lane a small hand-written file shows the failing
    check. `--disable function-to-arrow` avoids it. 0.9.0 does the same.
  - obfuscator.io, both lanes: the text that a kept debug protection checks can depend on injected dead
    code. Removing that code makes the check fail, and the output can loop where the input runs. We have
    seen this in files from javascript-obfuscator 0.18.8, 0.20.4, 0.23.2 and 0.28.5 minified with uglify-js.
    `--disable dead-code` avoids this, but a file minified with uglify-js can also need the workarounds
    of the self-defending and arrow function gaps above. 0.9.0 does the same.
  - When a program fails by calling a missing method, the error message may name the string decoder, or
    show the string it returned, where the input's message names a wrapper or alias of the decoder
    (`o[dec(...)] is not a function` instead of `o[w(...)] is not a function`); the error type and the
    place where it is thrown stay the same. This happens in both lanes, and 0.9.0 does it too.
- Closure Compiler:
  - Under `--unsafe`, 5 of 50 fixtures keep a state machine: a `break` that ends a `for...of` loop from
    inside a `try` with a `finally` (Closure's output closes the iterator twice), a generator that
    loops with `for...in`, and an `ADVANCED` async function that only throws. The default lane keeps the
    `$jscomp` runtime of classic scripts (45 of 50).
  - Two Closure files in one run keep their polyfills and helpers, in both lanes, because the
    polyfill code of one counts as something that may write a built-in the other relies on. An
    `ADVANCED` file next to an ordinary minified script often keeps them too, because the two share
    short names. Run the files one at a time to get the cleanup. Separate `--unsafe` outputs are for
    reading the code, not for loading together.
  - Default lane: `$jscomp.global` can stay in output with inherited classes, where 0.9.0 printed
    `globalThis`. A `super` call or `new this(...)` is enough, because the built-in scan cannot follow
    them.
  - `--unsafe`: a hand-written program that replaces methods of Closure's generator context through its
    own context argument (`context.constructor.prototype.yield = ...`) keeps its state machine, but the
    other generators become `function*` and no longer see the replaced method. 0.9.0 does the same.
- Default lane, several scripts in one run: the output can be wrong when one script keeps a value that
  may be the window (`const w = document.defaultView;`, `e.view`) and a built-in is replaced through
  it, by another script or by a function of the same script that gets the value as an argument.
  Calls in the other scripts may then be folded with the old built-in. Put such scripts into one
  file, in page order. 0.9.0 does the same.
- Default lane, also with one script: the output can be wrong when destructuring puts a value that may
  be the window into an undeclared variable or an object member (`({ defaultView: last } = document);`,
  `({ defaultView: box.w } = document);`) and a function that gets it as an argument replaces a
  built-in through it. 0.9.0 does the same.
- Default lane, also with one script: a value that comes straight out of an unknown call or off an
  event (`getW()`, `e.composedPath().pop()`, `e.relatedTarget`, `e.detail`) is never taken for the
  window. When it is the window and a built-in is replaced through it under a computed key
  (`w[k] = ...`), the output can be wrong. A key written out (`w.JSON = ...`) is handled. The same is
  not handled when the built-in is replaced through `Object.assign` or `Object.defineProperties`, even
  with the name written out: after `Object.assign(getW(), { JSON: myJSON })`, calls to `JSON.parse` can
  still be folded with the old `JSON`. The same happens when the name is held in a constant
  (`const k = "JSON"; lib.thing[k] = myJSON`, also through `Object.defineProperty`), and when `Object`
  itself is replaced this way (`Object.assign(lib.thing, { Object: myObject })`) and a later
  `Object.assign` call then replaces a built-in. For `Object`, writing the name out
  (`lib.thing.Object = myObject`) is not enough within one script. Nor is it always handled when other
  code hands out the built-in object itself (`JSON`, `String.prototype`, `Array.prototype`) and a
  method on it is replaced. 0.9.0 does the same.
- Error message text: in `[function () { x; return 1 }].m()`, turning the surrounding function into an
  arrow makes the message repeat `(intermediate value)`. In both lanes, `new (P || (P =
  Promise))(...)` becomes `new (P ||= Promise)(...)`, so the message says `P is not a constructor`
  instead of `(P || P) is not a constructor`. The error type and where it is thrown are unchanged.
  0.9.0 does the same.
- `--modern` output can be up to 2% larger than in 0.9.0. It no longer drops calls whose result became
  unused by its own rewrites when the called core-js helper was itself rewritten, for example `const
  wellKnownSymbol = requireWellKnownSymbol();` after its uses became `Symbol.iterator`, and in some
  bundles it keeps that helper module too. The code behaves the same.
- WebAssembly: code inside an `eval` or `Function` string that nests very deeply (in Chromium arrays
  from about 970 levels, a sum from about 4,100 terms) runs out of stack. The playground then shows the
  program unchanged with a warning. 0.9.0 does the same, at a smaller depth.
- The gaps listed for 0.9.0 still apply, except where an entry above says otherwise. js-confuser's medium
  and high presets are still mostly not decoded.

## [0.9.0] - 2026-12-12

This release is about speed and new obfuscators. Measured at the tag against 0.8.1, Krunker 10.0.7
runs 16.1% fewer native instructions in the default lane and 12.6% fewer under `--unsafe`, with
byte-identical output (9.06 s in the playground's wasm build). Stages, passes and whole-program
scans that would find nothing new on an unchanged program are now skipped or remembered, each with
an audit mode that reruns them and checks the answer. The playground's wasm build scans text with
SIMD and runs its long loops in chunks the browser can optimise. New coverage:
javascript-obfuscator-lite 1.0.4 (all 16 option cells under `--unsafe`, 11 in the default lane),
Google Closure Compiler `SIMPLE` and `ADVANCED` output (42 of 42 matrix fixtures under `--unsafe`),
AfterPack 1.2.2 (23 of 32 under `--unsafe`, 15 in the default lane), and much more of js-confuser's
control flow flattening and its presets (perfect fixtures 447 -> 669 under `--unsafe` and 410 -> 546
in the default lane, over a matrix that grew from 525 to 759 fixtures). Eight review rounds of the
new passes closed every confirmed wrong-output and blowup finding before the release (see Fixed).
The 5 s playground target for Krunker 10.0.7 was not reached (see Known gaps).

### Added

- AfterPack 1.2.2: the light preset's string envelope (a wrapper whose arguments spell
  `String.fromCharCode`, `split`, `map`, `join` and `charCodeAt` from coercion characters)
  decodes in a new prepare pass, `decode-afterpack-strings`, which evaluates every literal decoder
  call in the sandbox, peels up to four argument-free wrapper arrows around keyed decoders, and
  writes `globalThis` for the wrapper's global parameter. New passes also fold the opaque value and
  key the medium, hard and extreme presets open with (`fold-afterpack-opaque`), drop the unread
  step counter and copy-chain arrows (`remove-afterpack-steps`), replace `while ((s ^ 0) !== N)`
  state loops by their states in order (`unflatten-afterpack-states`) and write the loop helpers
  and self-applied trampoline loops back as loops (`restore-afterpack-loops`). The default lane
  decodes only where the built-in scan of the decoded program proves no built-in can be replaced;
  the scan now reads AfterPack's forwarding helpers as the built-ins they forward to. A decoder
  call or opaque read where an engine message would print its source (a callee, `new` target,
  tag, spread or iterated value) stays unless it provably reaches a function. AfterPack matrix
  (`fixtures/afterpack`, 4 presets x 8 sources, generated offline by `tools/afterpack`): default
  lane 15 of 32 (light 5, medium 4, hard 3, extreme 3), `--unsafe` 23 of 32 (light 8, medium 6,
  hard 5, extreme 4).
- The sandbox evaluator runs `Array.prototype.sort` when node would give the same result in any
  compare order: at most 256 elements with no hole or `undefined`, primitives only without a
  comparator, and a comparator that is one pure expression of its parameters and answers every
  pair consistently (checked both ways after a stable sort).
- javascript-obfuscator-lite 1.0.4 is pinned in `tools/javascript-obfuscator-lite` (run offline,
  `Math.random` seeded per cell) with a matrix in `fixtures/javascript-obfuscator-lite` (each option
  alone, defaults, defaults+eval and compact over the eight sources, 128 fixtures). Its plain
  string array is inlined when its string reads are bases, keys, spreads or iterated values, and
  `control-flow-switch` takes `switch (+order[i++])` with numeric case labels. With the entries
  below, the default lane is perfect on 11 of 16 cells and `--unsafe` on all 16.
- Closure Compiler `ADVANCED` output under `--unsafe`: the renamed generator, async and async
  generator runtimes, `inherits`, `construct` and `assign` are found by structural fingerprint
  (renamed properties are placeholders that must each bind one name, and every prototype method
  must be recognised), and inlined `makeIterator`, rest loops and `iteratorClose` blocks become
  patterns and `for...of` loops again, including loops whose `break` Closure folded into the loop
  test. Object, nested and parameter destructuring and `$jscomp.assign` spread and rest come back
  in both outputs, well-known symbol members merge into their object literal, `yield*` delegation
  and returned values come back in async generators, and a constructor that inlines its parent's
  body gets its `super(...)` call back. A class that must stay a function has its `inherits` call
  replaced by the four statements it runs, so the runtime can go. Closure matrix: `--unsafe` is
  now perfect on 42 of 42 (`SIMPLE` and `ADVANCED` 21 of 21 each); the default lane stays at 5.
- js-confuser: control flow flattening is undone together with every other option the matrix
  pairs it with (26 new cells, 234 fixtures): `compact: false`, minified and moved-declaration
  output, the AST scrambler, machines nested in machines, packed programs, string concealing, the
  tamper lock, dispatchers lifted into `let` functions, and variable masking. Templates now match
  on a normal form of the AST instead of tokens, the strings, globals and helpers passes read
  inside the `Function(param)` pack wrapper, and peeled layers get at least 2 MiB of stack. Under
  `--unsafe` the strings, helpers and cff passes no longer keep machinery that only global reach
  blocked, which the lane's premise already covers. In the default lane, nested machines and their
  unused tamper lock are undone on one trial and the fully recovered program is judged.
  js-confuser matrix (62 -> 88 cells): perfect fixtures 410 -> 546 in the default lane and
  447 -> 669 under `--unsafe`. The medium and high presets still keep most of their layers.
- `--report json` lists `library_candidates`: npm package names the input points at (import
  paths, banners, webpack module ids) that no collection library matched.
- The library collection grows from 207 packages and 605 versions to 1,998 packages and 6,122
  versions, picked from the most downloaded npm packages that ship browser code, and adds Babel
  ES5, swc ES5 and Vite ES2015 build lanes. A name declared in two packages is dropped, and a shape
  held by several packages stays with the most downloaded one. Function hit rates rise (a Vite app
  41 -> 50%, three.js rollup builds 45 -> 55%, single-library ES5 builds 37-40 -> 49-50%) with no
  false positives in the probe corpus. `cargo xtask library-collection build` now caches one entry
  per package version and builds only the missing ones.
- The playground fetches library shards from the release collection (checked by SHA-256 and kept
  in Cache Storage; nothing derived from the input is sent), and shows restored Svelte components
  in a Components tab, with a "Restore Svelte" switch and a zip download.
- `cargo xtask stage-work` counts the instructions each pipeline stage spends on nine fixtures
  under callgrind. CI fails a stage that grows more than 2% over `benches/stage-work.tsv`, or more
  than 5% over `benches/stage-work-release.tsv` (the counts at the last release) without a
  waiver. The scaling tests count instructions (or exact thread CPU time) instead of wall-clock
  time, so load on the machine no longer fails them.

- `--unsafe` turns Closure Compiler's async generators (`$jscomp.AsyncGeneratorWrapper`) back into
  `async function*` and its `for await` lowering (`makeAsyncIterator` with a nested `finally`)
  into `for await` loops; the generator reader now follows nested finally contexts.
- Closure Compiler's per-iteration loop objects (`$jscomp$loop`) become `let` bindings again:
  the loop head and body declare them, `o.x` reads and writes become `x`, and the calls that hand
  the object to a closure become the closure. Both lanes; the default lane when the built-in scan
  shows `Object.prototype` unwritten. A `makeIterator` loop over a reassigned parameter becomes
  `for...of` too.
- Closure Compiler array destructuring (`makeIterator` runs, holes, defaults and
  `arrayFromIterator` rest), `getRestArguments` and template objects become patterns, rest
  parameters and tagged templates: array and string literals and the other two in both lanes,
  any destructured value under `--unsafe`. Closure matrix: unsafe 17 -> 20 of 42.
- `--unsafe` turns Closure Compiler's `SIMPLE` generator and async state machines
  (`$jscomp.generator.createGenerator`, `asyncExecutePromiseGeneratorProgram`) back into `function*`
  and `async` functions: each address of the program is read on its own, and its
  `setCatchFinallyBlocks`/`enterCatchBlock`/`enterFinallyBlock` calls become `try` statements when
  every address keeps the handlers the restored `try` gives it. Closure matrix: unsafe 16 -> 17
  of 42 (the other generator fixtures now keep only their destructuring and rest helpers).
- A new cleanup pass, `inline-immediate-calls`, folds javascript-obfuscator-lite's assignment junk
  `function () { return LITERAL; }()` to the literal and inlines its binary wrappers
  `function (s, h) { return s OP h; }(a, b)` to `a OP b` in both lanes; the arguments are
  evaluated in the same order either way. javascript-obfuscator-lite matrix: assignment-junk and
  binary-expression 8/8 in both lanes.
- `unread-decoys` removes a write-only `var`, declared once with a literal and then only assigned
  literals in statements of their own (javascript-obfuscator-lite's zombie code), together with its
  assignments: inside functions and at the top level of CommonJS and module inputs in both lanes,
  and at the top level of a classic script under `--unsafe` when the program shows no way to
  reach the global object by its name and no other input is given.
- The built-in scan no longer counts `undefined`, `NaN` or `Infinity` used as a value as an alias
  of a built-in, and takes a `const` holding a fresh `Symbol("literal")` as a key that cannot name
  a prototype member, so the default lane peels javascript-obfuscator-lite's
  `eval(String.fromCharCode(...))` expression layers and inlines its string array beside such code.
  The string-array reach check reads `X.split("").reverse().join("")` over a known text under
  `--unsafe` (so `require` of a reversed `node:path` is a listed node module), and a Map method
  named by a string-array read keeps the Map sealed as a spelled-out name does.
  javascript-obfuscator-lite matrix: eval 7/8 and string-array 8/8 in the default lane, and
  defaults, defaults+eval and compact 8/8 under `--unsafe` (16 of 16 cells). The same reading
  lifts the default lane on the `mixed` source elsewhere: obfuscator.io 976 -> 995 perfect
  fixtures, js-confuser 27 -> 32 cells (526 -> 546 fixtures), obfuscator-versions 331 -> 332,
  obfuscator-plugins 97 -> 98 fixtures.
- Google Closure Compiler output: a new pass, `untranspile-closure`, recognises the `$jscomp`
  runtime of `SIMPLE` output and its renamed copy in `ADVANCED` output by structural
  fingerprint. The default lane turns `$jscomp.global` into `globalThis` and removes polyfill
  registrations for names node 22 has when they provably install nothing; `--unsafe` also turns
  `makeIterator` loops back into `for … of`, `[].concat(arrayFromIterable(x))` into `[...x]`, and
  removes the runtime nothing reads any more. A modified or shadowed runtime stays as written.
  Closure Compiler 20261201.0.0 is pinned in `tools/closure`, which compiles the untranspile
  feature sources at `SIMPLE` and `ADVANCED` into `fixtures/closure` (with `EXPECT` and
  `BASELINE`; `cargo xtask obf-options --dir fixtures/closure`).
- `--unsafe` turns Closure Compiler's `SIMPLE` classes back into `class` syntax: a constructor
  joined to its parent by `$jscomp.inherits`, its prototype and static method assignments and its
  `defineProperties` accessors become one class, `Parent.call(this, …)` becomes `super(…)`,
  `$jscomp.construct` forwards become the default constructor, and `Parent.prototype.m.call(this)`
  and `Reflect.get(Parent.prototype, "k", this)` become `super.m()` and `super.k`. A class called
  without `new`, enumerated with `for…in`, with its prototype written or listed, or with code that
  strict mode would run differently stays a function (`UNTRANSPILE_CLOSURE_CLASS_KEPT`). Closure
  matrix: unsafe 14 -> 16 of 42.
- JSFuck 0.4.0's `G`, `M` and `T`, read from fixed positions of `Date()`'s text, decode: the
  evaluator answers `(x + Date())[k]` from `x`'s text and the separators and `GMT` that node prints
  in every time zone, assuming the host clock reads a year from 0 to 9999 (a new premise in
  `docs/guarantees.md`). Encoder matrix: JSFuck 4/9 -> 5/9 in both lanes.
- A plugin matrix, `fixtures/obfuscator-plugins` (108 fixtures, generated by
  `tools/obfuscator-plugins/matrix.mjs` from pinned webpack-obfuscator 3.6.1,
  rollup-plugin-obfuscator 1.1.0, vite-plugin-javascript-obfuscator 3.1.0 and
  gulp-javascript-obfuscator 1.1.6), judged by `obf-options` in the nightly run. Every bundle runs
  like its source; `--unsafe` decodes all 108 and leaves 3 with transformObjectKeys sequences
  unmerged, the default lane is perfect on 93.
- javascript-obfuscator 5.11.0 is pinned in `tools/obfuscated` and covered by the version matrix
  (`fixtures/obfuscator-versions`, 78 new fixtures; the older cells are unchanged). `sweep.mjs
  --obfuscator javascript-obfuscator-5.11` runs the option sweep on it.
- A `check-refresh` cargo feature (`untwist-core`, forwarded by `untwist` and `untwist-cli`)
  compares every patched semantic refresh with a full rebuild: tests panic on a difference, the
  CLI aborts. CI's fuzz run uses a CLI built with it, and `cargo test --workspace --features
  untwist-core/check-refresh` runs the whole suite with it on.

### Changed

- The library collection's filter file is now a set of Rice-coded fingerprints of each shard's
  `(loose, exact)` keys (`shards/<sha256>.prints`, about 18.5 bits a row) instead of two Bloom
  filters per shard (36 bits a row), and `collection.json` no longer carries the string keys the
  filters replaced. For the 2,000-package collection the index a library run loads drops from
  12.8 MB (5.6 MB `collection.json` gzipped plus a 7.15 MB Bloom file) to 3.8 MB. A package is
  fetched only when at least three of its exact keys hit, one from a unit of 60 or more tokens, or
  the whole program does, the rule the matcher applies; loose-key hits no longer count. A typical
  app loads about 5.7 MB of package shards instead of 13 MB, Krunker 10.0.7 9.5 MB instead of
  27 MB, with the same matches. `oauth` (node only; its `lib/sha1.js` is a copy of Paul Johnston's
  SHA-1) is left out of the collection, and rows named `toConsumableArray` count as Babel helpers.
- The default lane's outside-code premise now covers node's `path` and `url` modules: a literal
  `require("node:path")` (or `path`, `node:url`, `url`), or a static import of one, returns node's
  own module, and a call of a listed export (`basename`, `extname`, `join`, `fileURLToPath`, ...)
  returns a primitive or a fresh value, never the global object. A program that prints
  `path.basename(...)` therefore no longer keeps its string array, in a plain script and in a
  webpack bundle that leaves the module as a real `require` external. A write to the module or an
  export, a module that escapes, an unresolved key, an unlisted member or a shadowed `require`
  keeps the old judgement. Four `mixed` cases of the plugin matrix (webpack-prod-default,
  webpack-dev-strings, webpack-prod-strings, vite-strings) are now perfect in the default lane
  (82 of 108), and the three heavy `mixed` cases lose their string arrays too. The default lane is
  perfect on 976 of 1,100 obfuscator-io option fixtures (was 915) and 331 of 801 version fixtures
  (was 324); `--unsafe` is unchanged.
- A bundler's helper prelude before a string-array rotator no longer blocks decoding under
  `--unsafe`: esbuild's, rollup's and vite's `var __defProp = Object.defineProperty;` and the
  other static reads off pristine built-ins count as inert there, and a `var` initialised with an
  arrow function counts as inert in both lanes. vite-plugin-javascript-obfuscator class bundles now
  lose both string arrays under `--unsafe`.
- The default lane turns `"a".concat(x, "b")` back into a template literal, the form
  javascript-obfuscator 5.10 and later give every template literal. It does so only while the
  built-in scan finds `String.prototype.concat` unpatched and no argument would be converted to a
  string later than in the call (`"".concat(o, f())` stays); `--unsafe` is unchanged.
- Faster: the early-error check now runs on the layer's own parse instead of parsing the input a
  second time, library tables parse their rows without a vector per row, and the string-array
  rotation memo is keyed with SipHash-1-3 instead of SHA-256. Krunker 10.0.7 runs about 1 G
  instructions (2.6%) fewer natively and 2.4 G (2.7%) fewer in the playground's wasm build;
  output is unchanged.
- The playground's wasm build is 5,606 bytes smaller: the early-error check strips parentheses
  with the JavaScript-only visitor instead of one that also walks TypeScript nodes, which plain
  JavaScript input never has. Output is unchanged.
- Faster and lighter: a decode unit's outcome is reused across traversals and rounds when it
  ran many decoder calls, not only when it ran many interpreter steps, and every reuse now spends
  the same fuel, decode steps and heap peak as decoding it again; the reuse key is SipHash-1-3
  instead of SHA-256. The `--unsafe` retry on a reprinted program parses that program once per
  decode instead of once per unit. Krunker 3.2.1 `--unsafe` runs 3.3 G instructions (4.1%) fewer
  and 3.2.4 `--unsafe` 1.5 G (2.0%) fewer, 10.0.7 and 2.6.9 about 0.3 G (0.9%) fewer in the default
  lane, and the peak memory of 3.2.1 and 3.2.4 `--unsafe` drops from about 840 MB to 579 MB; output
  is unchanged.
- The default lane now decodes javascript-obfuscator output whose global-object check tripped on
  keys and `require` specifiers that were still decoder or wrapper calls. When the check fails on
  a site that holds such a call whose value it could not use yet, the unit is decoded
  speculatively and the check runs again on the decoded program after the protections stage; if
  it still fails, the input is run again without the speculation and kept as before. Next to a
  proven webpack bootstrap, webpack 5's module cache
  (`var c = cache[id]; if (c !== undefined) return c.exports;`) is judged like the direct read
  `cache[id].exports`, and a webpack require call whose module id is a decoded string counts as a
  literal id. webpack-obfuscator bundles now lose their machinery in the default lane in 24 of
  the 45 cases of the wrapper matrix (was 0), and `require` behind function wrappers decodes.
  `obf-options` gains 16 default-lane passes (10 in `fixtures/obfuscator-io`, 6 in
  `fixtures/obfuscator-versions`), whose `EXPECT` lines are removed.
- The default lane decodes webpack-obfuscator bundles built with control-flow flattening and
  numbers turned into expressions, and removes the self-defending block beside a webpack 5
  bootstrap. A global-reach refusal on the bootstrap's own dispatch (`table[id](module,
  module.exports, require)` inside the require function) is now decoded speculatively even when
  its decoder calls already have values, since the bootstrap is only provable once the
  control-flow proxies around it are inlined. The self-defending built-in scan, when it refuses,
  proves the bootstrap and reads `table[id]` and `cache[id]` as plain keys when every module id is
  an integer or a path; a written table, an escaping require or an outside module id keeps the
  block. In `fixtures/obfuscator-plugins` the default lane goes from 0 to 8 of 9 on
  webpack-prod-heavy and from 0 to 7 of 9 on webpack-prod-self-defending (78 to 93 of 108).
- Faster semantic refresh after each fixpoint round: the patch walk remembers, per function
  context, whether a reference still resolves to its binding, and filters scope bindings by a
  256-bit name set instead of 64 bits. The refresh costs 8% fewer instructions on Krunker 10.0.7
  (4.09 G to 3.77 G; 3.6% fewer under `--unsafe`), about 0.9% of the whole run (0.5% under
  `--unsafe`); output is unchanged.
- JScrewIt output for text with `?` or `%` is peeled in both lanes. While it computes a loader's
  text, the layer evaluator now prints a regular expression made by `RegExp()` (`/(?:)/`) and
  prints `Intl` as `[object Intl]` (JScrewIt's `j`, which it needs for the `atob` text behind
  `?` and `%`); any other use of `Intl` stops the evaluator. When the evaluator stops on an
  unmodelled form after it has run a `Function` text on the way, the layer is kept with the
  `LAYER_BAILED` note instead of no note at all.
- A layer text whose computed key is literal arithmetic (`w[1 - 1]`) is no longer taken to reach
  the global object, so such an eval text with a top-level `var` is peeled in both lanes.
- `--unsafe` drops the aaencode and jjencode setup statements more often: a `for`-`in` or
  `for`-`of` in the decoded text and a string equal to one of the setup's names (`f("o")`) no
  longer keep them. The decoded text must instead pass the default lane's global-object scan
  for the setup's names.
- Faster: a deobfuscate stage, pass group or repeated decode whose last run at the same program
  changed nothing is skipped and its notes, fuel, decode stats and heap peak are replayed (a
  rotation memo hit now charges the fuel its search spent, so a warm decode spends the same as a
  cold one). Two whole-program scans, the built-ins scan's lazy facts, the init order of
  `merge-object-assignments`, the library match across renames that keep every shape, the
  deferred decode retry and `untranspile-helpers`' trust round are reused instead of rebuilt; the
  jsx stage is skipped when no call can start a jsx plan, and js-confuser template and masking
  work stops early on inputs that cannot match. Each reuse has a native audit switch
  (`UNTWIST_SKIP_AUDIT`, `UNTWIST_MEMO_AUDIT`, `UNTWIST_SCAN_AUDIT`, `UNTWIST_NAMES_AUDIT`,
  `UNTWIST_ORDER_AUDIT`, `UNTWIST_ROUND_AUDIT`, `UNTWIST_DECODE_AUDIT`, `UNTWIST_JSX_AUDIT`)
  that recomputes it and stops on any difference, and the fixture corpus runs under each. With
  the earlier entries, Krunker 10.0.7 runs 16.1% fewer native instructions than in 0.8.1 (12.6%
  fewer under `--unsafe`). Output is byte-identical.
- The playground's wasm build uses `simd128` and memchr for whole-program text scans, and runs the
  depth scanner, the alias solve and the library table parse in chunks so V8 can move them out of
  its baseline tier. The playground now needs Chrome 91, Firefox 89 or Safari 16.4 or later.
  Krunker 10.0.7 takes 9.06 s in the playground at the tag (10.1 s in 0.8.1).
- The library collection costs less to load: fingerprints decode a word at a time, loaded shards
  are merged once, and shard rows are grouped by module so they compress better (about 7% smaller
  downloads). Krunker with the collection loaded runs fewer instructions than before the ES5 lanes
  were added; output is unchanged.

### Fixed

- Review fixes for the new js-confuser passes (r21a): pack getters stay when the wrapper can run
  again or under `with`; the masking undo keeps the rest array when the function reads its own
  `length`, `new.target`, deletes a slot or calls a slot with a `this` it would lose; the
  scrambler undo leaves calls under `with`; the literal moves run in one scan per round (8,000
  arrays: 8.6 s -> 0.15 s).
- Review fixes for javascript-obfuscator-lite (r21b): zombie-var removal has its own inertness
  check (BigInt mixing, `in`, `instanceof` and operators over a regex keep the var); a string-array
  read below a failing call, `new`, tag, iteration or destructuring keeps the array; an IIFE whose
  result is called, constructed, tagged, iterated or destructured is not folded.
- Review fixes for Closure (r21c, r21e, r21f, r21g): a loop property named `Infinity` or `NaN`
  keeps its loop object; the printer writes `1 / 0` and `0 / 0` where `Infinity` or `NaN` is
  shadowed; template objects become tagged templates in the default lane only for tags that read
  the strings by index or length; async generators that may yield a thenable, classes whose
  parent's `prototype` is written or whose methods shadow accessors, programs with `with`, and
  runtimes whose placeholders are named like `Object.prototype` members or that another input
  names keep their lowered form; a default-lane object temporary no longer nests under an array
  pattern, and a function value held in a temporary keeps its name. Blowups fixed: a 60-byte
  generator input that grew to 2.9 GB now takes 0.08 s, a refused chain of 4,000 classes
  62 s -> 0.23 s, a 1.26 MB destructuring input 54 s -> 0.3 s, and 32,000 to 64,000 runtime
  aliases run in under a second.
- Review fixes for AfterPack (r21d to r21h): the opaque fold reads only a hoisted `var` as
  `undefined` and leaves names an Annex B function may overwrite; counters, loop sites and state
  machines are kept when a parameter, a `switch` case, a closure, `yield`/`await`, a label or
  another input could observe the change; `for...of` over a non-literal still reports
  `o is not iterable`; the global parameter is kept when the body deletes or reassigns
  `globalThis`; all decoder calls of an envelope share one evaluation budget (20,000 sites of a
  decoder that never finishes: 165 s -> 0.5 s) and the sandbox is parsed once (4,000 sites beside
  a 4,000-statement decoder: 1.7 s -> 0.3 s).
- `dead-code` no longer folds a conditional or logical where an engine message prints its source
  (a callee, `new` target, tag, spread, `for...of` or destructuring source), unless the callee
  provably picks a function, so a `TypeError` message keeps the source's text. `import()` sources,
  `++`/`--` operands and assignment targets count as printed positions too, and a declared function
  counts as callable only when it is initialised on entry.
- A pass walk gives a node that a program hook left without a scope a fresh child scope, instead
  of skipping the traversal's body walk; an `eval` after such a node is now recorded in its own
  function.
- `cargo xtask stage-work` refuses a waiver whose percent is not a positive finite number, and the
  release gate compares only fixtures present in both tables.

### Known gaps

- The 5 s target for Krunker 10.0.7 in the playground was not reached: it takes 9.06 s.
- Closure Compiler:
  - A generator that calls `jumpThroughFinallyBlocks` or `forIn` keeps its state machine.
  - An async generator whose yielded or returned value may be a thenable keeps
    `AsyncGeneratorWrapper`, since native `yield` and `return` await it and the wrapper does not.
  - `ADVANCED` for-of-exits output still carries dead leftovers of the lowered loop.
  - The default lane keeps Closure's lowered computed members (`$jscomp$compprop` temporaries)
    as assignments to an object literal (`ADVANCED` for-of-exits and generators), and keeps the
    `$jscomp` runtime definitions (37 of 42 fixtures); only `--unsafe` removes them.
- AfterPack: 15 of 32 matrix fixtures are perfect in the default lane and 23 of 32 under
  `--unsafe`. In the default lane 13 runs stop because the program passes built-ins around as
  values (`afterpack-aliased`); in both lanes, opaque reads and copy chains that sit where a
  `TypeError` would print them and cannot be shown to be a function or iterable keep the envelope
  (`afterpack-error-text`).
- js-confuser's medium and high presets, `cff+global-concealing`, `cff+rgf`,
  `cff+lock-integrity`, the anti-debug lock and the self-defending preset pairs are not decoded.
- In both lanes, some older unminify rewrites (the sequence split in a destructuring or
  `for...of` source, string and constant method folds, `(void 0)` to `undefined`, and dropped
  parentheses around nested logicals) can change the source text an engine `TypeError` message
  quotes, for example `(void 0) is not a function` becomes `undefined is not a function`. The
  error type and where it is thrown are unchanged. This was already the case in 0.8.
- The gaps listed for 0.8.0 still apply, except where an entry above says otherwise; the other
  known divergences are listed in `docs/known-divergences/`.

## [0.8.1] - 2026-12-05

### Fixed

- The playground is no longer slow on files with very long lines. Tracing spans back through a
  reprint (the `links`, refusal and decoded-string views) found each column by walking its line
  from the start; it now jumps through the UTF-16 index kept every 4 KiB. Krunker 3.2.1 and
  3.2.4 under `--unsafe` with the playground's views took about 400 s in wasm and now take
  about the same as without them.

## [0.8.0] - 2026-12-04

Untwist's output is now close to a fixed point: run again on its own output, it changes nothing
on all but 9 fixture outputs, which a new release test names one by one (see Known gaps for the
rest). The points-to analysis is on in the default lane, so a built-in patched through a host
value that may hold the global object is seen. Under `--unsafe`, all but two of the 2,188
javascript-obfuscator sweep cases (option combinations and re-obfuscated multi-layer stacks) now
decode fully. The own-file guard follows many more ways of reaching the input's own file, a
whole-program `eval` that declares CommonJS names is spliced inside a block, and the regex
engine's backtracking memory counts against the heap budget. The BLA sweep now records each
case's exact outcome; all 276 cases still give no wrong output in either lane.

### Added

- A release-only rerun test (`cargo test --release -p untwist-cli --test fixed_point`) runs every
  behaviour, reference and unminify fixture twice in both lanes, without `--rename` and with
  `mangle` and `smart`, and fails on any output that moves (or whose second run fails) and is not
  named in `crates/untwist-cli/tests/fixed-point-allowlist.txt`, or on an entry that has become a
  fixed point.

### Changed

- The points-to analysis is on in the default lane. When the built-in alias scan refuses nothing,
  it also refuses a decode when a host value may hold the global object and a write through it
  may replace a built-in the decoders use: `document.defaultView`, a parameter of a callback host
  code calls, a default parameter, a generator's return value, a function bound with no receiver,
  the value of `super()` (the class's current prototype, so `Object.setPrototypeOf` on a derived
  class counts) and the value of an indirect `eval`, which may be anything its text computes.
  A classic script's top-level `var` may hold a host value unless the script assigns it before
  any read (`var NS = NS || {}`, `var document;`), and so may one read through the global object
  (`var NS = window.NS || {}`), a name declared only by a function in a block, and a top-level
  binding another given input names. The analysis takes host code not to rewrite a script's
  top-level bindings, counts code text only where `Function`, `eval` or a timer may run it
  (`eval` text is parsed as a script, `Function` text also as an async or generator body), reads
  number keys off built-ins as no member, and works within a step budget of 8 steps per input byte
  (at least 200,000). Where the budget runs out, the alias scan alone decides, as before, and a
  note says so (`POINTS_TO_GAVE_UP`). `docs/known-divergences/deobfuscate.md` lists the names
  behind which a host value counts as the global object. One real shape is newly kept in the
  default lane (`fixtures/real-shapes/loader-9.0-10.0.js`).
- `--rename unique` with several inputs: an input holds its renaming turn until the rename that
  follows the tidy stage is done, so the closing stages of different inputs run one after
  another (earlier stages stay parallel) and `-j N` gives the same output as `-j 1`.
- `tools/bla-sweep/EXPECT` records each lane's exact outcome (verdict, predicates left and
  bla-agents names left), so a case that falls back from a perfect decode, or keeps more
  machinery than before, fails the sweep; improvements are listed.
- The obfuscator.io sweep skips an input as `console-disable-broken` when a layer sets
  `disableConsoleOutput`, the file prints what the source prints, and a run with the console
  methods watched shows it assigns none of them (a later `renameProperties` layer renamed the keys
  its callback reads, as in pw035-m3 empty-log). Under `--unsafe`, an output that prints the source
  only once the console methods are read-only fails as `console-disable-left` instead of
  `output-differs`.

### Fixed

- A second run changes much less of the first run's output. With `--rename mangle`, 196 fixture
  outputs (default lane) and 101 (`--unsafe`) moved on a second run; now 1 and 2 do.
  - When the tidy stage splits a reassigned binding and a rename mode is on, the rename runs once
    more on the tidied program (unique mode restarts its numbering for it), so a second run no
    longer renames the split versions or the binding they came from.
  - A library banner for a helper at the very start of the file sits above its declaration, not
    inside its body, so the second run no longer adds it again.
  - The unminify and cleanup rounds that settle the program also run dead-code, so a test that
    becomes constant late (`if (true)`, `true || !k`) is folded in the same run.
  - An `else` block that holds only an `if` once var-to-let hoists its `var` out becomes
    `else if`.
  - A `var` named `let` (or another name var-to-let refuses) is declared `const` or `let` once
    `--rename` has renamed it.
  - `--rename unique` output stays a fixed point when an input is run a second time to verify a
    decode: every rerun starts from the names the input began with, instead of numbering after
    the first attempt's (`arr9` where a rerun of the output gives `arr5`).
- Own-file guard: more ways of reaching the input's own file are followed, so such an input that
  reads a file is passed through unchanged in both lanes instead of rewritten.
  - A spelled-out path that ends in a script extension (`"/srv/app/main.js"`,
    `path.join(__dirname, "main.js")`, `` `${__dirname}/main.cjs` ``), judged as one text after
    its constant pieces are joined (`__dirname + "/" + "main.js"`, templates, `"".concat`,
    `__dirname.concat(...)`, array `join`, `join(path.sep)`, `path.format`, `Buffer.from`). A
    directory (`__dirname`, `process.cwd()`, `module.path`, `import.meta.dirname`) joined with a
    name that is not spelled may be the own file. A file name computed with only its suffix
    spelled (webpack's async-node chunk loader, `"/" + id + ".chunk.js"`) still names another
    file.
  - `process` taken as a value (`var p = process`, `const { argv } = process`, `f(process)`,
    `globalThis.process`, `({ process: q } = globalThis)`) or reached through its module
    (`require("process")`, `import { argv } from "node:process"`, `await import("node:process")`,
    `import("process").then(...)`), `process["argv"]`, `process?.argv` and
    `module.constructor._load("fs")`.
  - A read through a reader under another name (`var r = fs.readFileSync`,
    `import { readFileSync as r }`, `.bind`, `util.promisify`, an assignment, a chain, an object
    field, a command alias), a read with a callback, and a spelled-path read whose bytes are kept
    (`var d = fs.readFileSync("./main.js")`).
  - A call counts as a file read when it is reached from `fs`, `fs/promises` or `child_process`,
    or, once the input names its own file or takes `process` as a value, on any receiver not
    proven to be something else (`__importDefault(require("fs"))`, `createRequire`, `fs-extra`, a
    parameter or an object field). Only a regular expression, a string or number literal and an
    undeclared global object are exempt (a local named `self`, `window`, `global` or `document` is
    no global object), so `/re/.exec(...)` and `window.open(...)` no longer count and UMD wrappers
    that test for `process` and `require` are processed again.
  - When `process` taken as a value is the only reason, the input is rewritten and the guard
    judges the output again, keeping what the input spelled, and passes the input through if the
    output may still read its own file. An obfuscated node script whose `process[decoder(...)]`
    decodes to `process.env` is deobfuscated again.
- A whole-program `eval("let module = 1; ...")` in a CommonJS input is spliced inside a block under
  `--unsafe` (kept when the text is strict or also declares a function), so the output no longer
  clashes with the CommonJS wrapper's `module` and prints what node prints.
- The regex engine's backtracking states are charged to the heap budget: a search stops with the
  budget bail when they pass what the budget has left (`/(x+)/.test(s)` on 1 Mi units held about
  100 MB outside it), and a search that fits charges its peak while it runs.
- More re-obfuscated javascript-obfuscator inputs decode fully under `--unsafe`:
  - a wrapper runner strip whose watched uses a later layer round removes is judged after that
    round (pw023-m3);
  - a dispatch switch whose sequence or iterator is read in a dead-code branch inside its cases is
    unflattened, with those reads verified like other speculated escapes (rnd001-m3);
  - a one-key forwarder object inside a function, the shape a later layer's `renameProperties`
    leaves, is inlined like any control-flow object (pw039-m3 twice);
  - a control-flow object whose only escape is a dead-code copy that reads it as a key (`K[B]`)
    inside a branch that becomes dead only after other objects are folded is folded also when the
    program has no string array or decoder left but declares a call controller; as before, the
    input is run again without that fold unless the escape is gone from the final output. This
    removes the working console-disable callback that silenced pw038-n2 classes and pw038-n3
    mixed.
- A stateful decoder unit decodes past a call that throws, in both lanes, when the call throws
  without any watched read or write of decoder state (memo, init flag, its containers), both after
  the calls before it and from a fresh decoder. The call that throws stays as written. A
  captured-closure memo, or a thrown call that touches decoder state, still keeps the unit.
- The JSON report's `memory_peak` no longer depends on which input ran before on a worker, so
  `-j 4` and `-j 1` reports agree again.
- Code text handed to many `Function`/`setTimeout`/`eval` sites is parsed once per distinct text
  instead of once per site (a 205 KB input with 500 `Function(s)` sites: 9.0 s to 0.3 s; 518 KB
  with 20,000 `setTimeout(s, 0)` sites: over 200 s to 2.7 s).
- A cached decoded string inlined at many sites no longer makes the points-to alias check copy
  the text once per site (1,000 sites of one 4 MB value peaked at 4 GB and ran past the memory
  budget; now 120 MB, as before the analysis was turned on).
- The collection generator's `browser` rule also reads a `browser` condition in a package's
  `exports` or `imports` map, so no complete rows are written for such a package.

### Known gaps

- A second run still changes some outputs:
  - 9 fixture outputs, listed with their causes in
    `crates/untwist-cli/tests/fixed-point-allowlist.txt`: a decoder whose reassigned parameter the
    tidy stage splits only at the end, so the second run decodes its calls (3 rename modes); an
    `eval` whose text becomes a literal only after deobfuscation under `--unsafe`, peeled only on
    the second run since peeling it late would drop the source map (3); a rename past a direct
    `eval` (2); smart names built on the first run's names (1).
  - The Krunker samples: 2 or 3 of the 5 move on a second run in the default lane (depending on
    the rename mode) and 4 of 5 under `--unsafe`. Causes: a bundle skips the tidy stage's
    reassigned-parameter split on the first run but not on its unpacked output, control-flow
    objects that need the lexical stage's `const` proof, a few late folds, `var` order, and a
    comment indent.
  - A second `--unsafe` run moves 47 obfuscator.io sweep outputs (a reassigned name split after
    the first run).
- `--unsafe` assumes protections never fire. Where one fires on the input (obfuscator.io's console
  disable under relayer stacks, the self-defending trap of obfuscator.io 0.x on a reformatted
  file), the output prints what the source prints, not what the input prints. The default lane
  keeps those protections. A console-disable callback that the unminify and lexical stages
  reshape before the control-flow passes see it (an output made with those passes disabled, or a
  file another tool reformatted) is kept under `--unsafe`: its dispatcher is not unflattened and
  the template does not match.
- Two sweep cases still fail under `--unsafe` (`rnd022-m3--control`, `rnd031-n3--empty-log`): a
  stateful decoder unit with a call that throws after it reads the memo or the init flag is kept,
  since another call of the unit can fill that memo slot first.
- Points-to analysis:
  - It runs out of its budget, and gives up quickly, on obfuscator.io self-defending and
    console-disable code, and does not settle even at 4M steps on two adversarial rows (a definer
    called with a spread argument, and through `Reflect.apply`). The alias scan alone decides
    there.
  - A host value that is the global object itself is taken for it only when read through one of
    the names the known-divergences entry lists, so a host value under another name, a parameter
    of a host callback, the `this` host code supplies to a strict function, a caught value or a
    settled promise value is still decoded.
  - The `super()` rule holds for one class level: a parent whose constructor returns the global
    object, reached through a middle class with a default constructor
    (`class C extends A {} class D extends C {}`), is still decoded.
  - `Array.prototype.flat` is modelled as one level, so `[[[document.defaultView]]].flat(2)` loses
    the element.
- The own-file guard assumes no code reaches its own file in a way it does not follow: a path
  without a script extension or held in a variable in an input that names no own-path marker, an
  extension split across pieces (`"./main." + "js"`), a `join` or `resolve` reached through an
  alias, a directory or suffix held in a variable, `String.prototype.concat.call(...)`, a reader
  stored by a member assignment, a global object held in a variable
  (`var g = globalThis; g.process.argv`), a marker not spelled exactly (`module["filename"]`,
  `module?.filename`), `Object.keys(require.cache)`, a directory listing
  (`fs.readdirSync(__dirname)`), a command text that names the file in the middle
  (`execSync("cat main.cjs | wc -c")`), and a read hidden in a string array (the obfuscator.io
  shape of a script that reads itself).
- A passed-through input written to stdout gets a trailing newline, so an input that prints its
  own length prints one more there; `-o` writes it byte for byte.
- js-confuser lock source checks of other shapes (`Reflect.apply(r.test, r, [f])`,
  `r[k].bind(r)(f)`, a regexp passed in or built elsewhere, a function reached through
  `arguments.callee` or returned from an IIFE, and similar) are not recognised; none of 205
  js-confuser outputs has one.
- The other known divergences are listed in `docs/known-divergences/`.

## [0.7.0] - 2026-12-02

This is the last planned release. It adds js-confuser decoding, an external library collection,
an MCP server for AI agents, prebuilt binaries and Svelte and Solid component restore. The review
rounds of this cycle mostly made both lanes refuse more: where a rewrite could change what a
program does, the code is kept (with a note) or the input is passed through unchanged.
[`docs/guarantees.md`](docs/guarantees.md) says what each lane promises.

### Added

- js-confuser 2.x decoding: string concealing (also with custom string encodings, run in the
  sandboxed evaluator, and with the presets' minify, moved declarations and scrambling), global
  concealing, the calculator, the duplicate-literal array, opaque predicates, `dispatcher`,
  `flatten`, `controlFlowFlattening`, and `lock.selfDefending` and `lock.integrity` checks that
  pass on the input. Each is matched against js-confuser's templates and refused when other code
  names its machinery or, in the default lane, when the built-ins it relies on may be patched.
  The option matrix is in `fixtures/js-confuser`
  (`cargo xtask obf-options --dir fixtures/js-confuser`).
- Encoded loaders: a script whose last statement hands a computed text to `Function` or `eval`
  (JSFuck, JScrewIt, jjencode, aaencode, hand-written loaders) is peeled when the evaluator can
  run what comes before it without observable effects. Fixtures in `fixtures/encoders/`.
- bla-agents: int32 opaque predicates are folded from known bits (`& | ^ ~ + - << >> >>>`,
  `Math.imul`), OR/XOR identities and never-written counters fold, the 3.6.1 seed and its
  per-function frames are computed, and split strings become one literal again. The sweep in
  `tools/bla-sweep` (276 cases, run nightly) gives no wrong output in either lane.
- CommonJS input: a `.cjs` file, or any input with `--source-type commonjs`, runs inside node's
  module wrapper, so its top-level names are local to it. `--source-type script|module|commonjs`
  overrides the extension. In CommonJS input, unread top-level functions and literal data are
  removed (`unread-decoys`), and `--rename smart` names a binding after the key it is exported as.
- Library collection: `--libraries <cache|builtin|none|DIR|FILE.table.gz|URL>` (repeatable) reads
  an external collection of library shapes; only the shards whose bloom filters the program hits
  are loaded, each checked against its size and SHA-256. `untwist libraries update [--url URL]`,
  `status` and `clear` keep it in a local cache, which `--libraries cache` (the default) uses
  when present. Nothing else uses the network. Releases build the collection
  (207 packages, 605 versions), serve it under `untwist.dev/libraries/` and attach it to the
  GitHub release. `cargo xtask library-collection select|build|pack|hints` builds one yourself.
  `--report json` gains `collection`, and the wasm API gains `load_library_collection`,
  `library_wanted` and `load_library_shard`.
- `--library-imports` (opt-in, needs `-o`): an unpacked CommonJS module that is an exact, whole
  file of a library package becomes `module.exports = require("pkg/file")`, and `package.json`
  pins the versions. It fails closed: a module is kept (with the reason in the report's
  `library_imports`) when anything about it or its package does not line up, nothing is replaced
  unless every module under `node_modules/` is, and only collection shards marked
  `complete-checked` are trusted. Not in the wasm build.
- `untwist mcp` serves Untwist to AI agents over the Model Context Protocol on stdio, with the
  tools `deobfuscate`, `unpack`, `restore`, `read_output`, `explain`, `fetch` and `libraries`.
  Paths are confined to a workspace directory and the engine runs in a child process with a time
  limit. It updates itself from GitHub releases after checking the archive's SHA-256 and the
  Ed25519 signature by the release key built into the binary (`--no-auto-update` or
  `UNTWIST_MCP_AUTO_UPDATE=0` turn it off). The `untwist-mcp` npm package
  (`npx -y untwist-mcp@latest`) downloads the matching release binary, checks it against the
  SHA-256 recorded at publish time and runs `untwist mcp`. See `docs/mcp.md`.
- `untwist update` and `untwist update --check` update the binary by hand, with the same checks.
  `update`, `mcp` and `libraries` are commands now; read a file of that name as `untwist ./update`.
- `--restore svelte` and `--restore solid` (also `--restore svelte,solid`) write each Svelte 5 or
  SolidJS component found in the output as a `.svelte` or `.jsx` file beside the file that holds
  it, from compiler output, Rollup or Vite bundles, and minified (Terser, esbuild) bundles, where
  the runtime functions are found by their code shape. A component that cannot be mapped is left
  as JavaScript with a note. The JavaScript output is the same with or without the flag.
- `--view-split DIR` writes a read-only module view of an output that stays one file:
  `index.json`, `index.md` and one slice of the output per unit (bundler runtime, modules of a
  module table, Rollup commonjs wrappers, groups of top-level statements), labelled with the
  library that covers them. The output is unchanged; `--report json` carries the index as
  `view_split`. Not in the wasm build.
- `--report json` carries `schema_version` (`1`). `docs/report.schema.json` is its JSON Schema and
  `docs/report.md` gives the compatibility rules.
- `docs/guarantees.md`: what the default lane and `--unsafe` promise, their premises, what
  neither promises, the gates that check it against node, and one line per note code (a test
  keeps it in step with the note catalogue).
- Prebuilt CLI binaries for x86_64 and aarch64 Linux (glibc), x86_64 and aarch64
  macOS and x86_64 Windows are attached to each GitHub release with signed SHA-256 files. A
  nightly workflow runs the obfuscator option matrices, the javascript-obfuscator and BLA sweeps,
  the Svelte and Solid restore harnesses, the release-only tests and the binary builds.
- `--types` phase 2: result types of built-ins (arrays, typed arrays, maps, sets, dates, regexps
  and `Object`/`Date` statics) and parameter types of sloppy functions from their visible calls,
  each only where the default lane's built-ins scan or the `--unsafe` premise allows.
- Bundle shapes: uglify-js merged variables are split again, leading assignments become their own
  statements and `typeof x == "s"` becomes `===`; `Math.pow(a, b)` becomes `a ** b` when the
  operands rule out a BigInt mismatch; under `--unsafe`, Babel's array index loops and loose
  `for...of` helpers become `for...of` over fresh arrays; Parcel 2.9 hoisted output and minified
  Parcel 2.9 and 2.12 hoisted output are split under `--unsafe`.

### Changed

- The wasm build is 2.18 MB smaller (gzip 5.73 to 5.37 MB): the cold visitors share one walker.
  The native build and the output are unchanged.
- The core-js fingerprint table is the CLI feature `libraries-corejs` (on by default). A binary
  built with `--no-default-features` names core-js only with a collection that holds it.
- Smart rename: `getX` only for functions without side effects, `createX` for ones that build
  and return a value, wrappers named after their target, `Ctor`, `instance` and `result` for
  constructed parameters and call results.
- After the tidy stage changes code, the lexical passes run again, so variables it splits out
  become `let` or `const` in one run.

### Fixed

- Own-file guard: an input that may read its own file (`__filename`, `import.meta`,
  `process.argv[1]` and their forms, through `readFileSync`, `fetch`, `exec` and the like) is
  passed through unchanged in both lanes, since a rewrite changes the bytes it reads (BLA's
  `selfSeal` threw `integrity check failed`). The guard fails closed on reads it cannot follow
  and no longer fires on a path resolved against the own file (Vite's
  `new URL('/x.wasm', import.meta.url)` in three.js).
- Loader and eval layers: a text that would see or declare different bindings once spliced in
  place (CommonJS wrapper names, a prefix `var`, `let`/`const`/`class` another input declares,
  a direct `eval` inside) is kept; a multi-input `--unsafe` run no longer turns an eval layer's
  `let`, `const` and `class` into shared script bindings.
- Decoder aliases: a lazy-decoder copy read back through `this.t` or `globalThis` is no longer
  redirected; another input's value passed to a built-in that only coerces it (`String`,
  `Math.max`) no longer stops decoding in the default lane.
- `--unsafe` keeps a decoder wrapper call whose argument reads an undeclared name or a binding in
  its dead zone, and keeps a callback as a function when a local callee may construct it or the
  call has a spread before it.
- js-confuser: a kept self-defending lock or integrity check no longer hangs the output when the
  checked function is reprinted (the input is passed through with a note), and dispatcher,
  flatten and control-flow flattening refuse more shapes (review rounds r17, r18a, r19a, r20a).
- `split-merged-vars` no longer splits a `var` read before its first version, which threw a
  `ReferenceError` or read the wrong binding (r20d).
- Library collection: shard and filter paths are confined to `shards/`, fetched files are cached
  only under their SHA-256 name, loads stop at 4096 files, a FIFO or `/dev/zero` no longer hangs
  the loader, shards load only when the program can match them (2 KB input: 5 of 476 shards
  instead of 81), and the generator's rows are stricter (r18b, r19d).
- MCP server and updater: `fetch` finds script tags in linear time and stops at its deadline,
  work directories that are links or hidden are refused, names and invisible characters in
  results are escaped, the updater removes only files it made and only after its checks, and the
  launcher re-checks the extracted binary (r19d, r20c).
- `--unsafe` no longer reruns a decode that failed with the same inputs; on the slowest fuzz
  inputs it takes about half as long. A rotator that never settles took 16 s in the default lane
  on a 2.7 KB input, now 3.3 s. The self-defending reader is linear in the number of regexp
  bindings (4.4 MB input: 7.3 s to 1.0 s native, 10.3 s to 1.0 s in wasm).
- `--rename` treats a catch parameter as bound where its pattern defaults run.
- Linking a Parcel entry with many hoisted helpers is linear again (64k modules: 17.2 s to 3.8 s
  in a debug build).
- Svelte and Solid restore trust runtime names only where the fingerprinted runtime is, so a user
  function named like a runtime export stays the user's (r17, r18b, r20b).
- The JavaScript output is the same with and without `--restore`.
- Fuzz campaign: new `options` and `libraries` targets, and fixes for the internal errors and
  differential findings they turned up.

### Known gaps

- A second run changes the output of some inputs. `--rename` output is not idempotent: a second
  run renames the declarations the tidy stage split out. A second run can also split reassigned
  parameters that the first run left alone. game.js still changes in both lanes on a second run
  (declaration order, `var` to `const`, `else { if }` to `else if`, and a late constant fold under
  `--unsafe`); its rerun tests need `fixtures/real-world/game.js`, which is not in the repository,
  so the nightly skips them.
- The points-to analysis ships switched off. Without it the default lane does not take a few
  host values for the global object (`document.defaultView`, a parameter of a callback host code
  calls, a generator's return value and others listed in `docs/known-divergences/deobfuscate.md`),
  so a built-in patched through one of them is not seen and a decode can be wrong.
- `--unsafe` assumes protections never fire. Where one fires on the input (obfuscator.io's console
  disable under relayer stacks, the self-defending trap of obfuscator.io 0.x on a reformatted
  file), the output prints what the source prints, not what the input prints. The default lane
  keeps those protections.
- An input that reaches its own file in a way the guard does not follow (a spelled-out path,
  `__dirname` joined with its name, `process` taken as a value) is rewritten in both lanes.
- js-confuser lock source checks of other shapes (`Reflect.apply(r.test, r, [f])`,
  `r[k].bind(r)(f)`, a regexp passed in or built elsewhere, a function reached through
  `arguments.callee` or returned from an IIFE, and similar) are not recognised; none of 205
  js-confuser outputs has one.
- A whole-program `eval("let module = 1; ...")` in a `.cjs` input is spliced bare under
  `--unsafe`, so the output is a SyntaxError.
- The collection generator's `browser` rule reads only the `browser` field, not an `imports` map
  with a `browser` condition.
- `tools/bla-sweep/EXPECT` records `kept` for every case, so a case that falls back from a perfect
  decode to `kept` does not fail the sweep.
- The regex engine's backtracking memory is not charged to the heap budget.
- The other known divergences are listed in `docs/known-divergences/`.

## [0.6.0] - 2026-11-24

There is no 0.5.1: the readability work planned for it ships in this release, together with
library recognition, `--modern`, `--split-assume-modules` and experimental `--types`. The
soundness review of the default lane went on, so some inputs that 0.5.0 decoded or unpacked now
keep that code (with a note) where the rewrite could change what the program does.
Every javascript-obfuscator 5 option combination is now checked before a release: applied once,
it decodes fully in both lanes, and the default lane never gives wrong output.

### Added

- Library recognition: copies of core-js 3.x, regenerator-runtime, tslib, @babel/runtime and
  @swc/helpers are recognised by their exact shape, also when terser inlined or mangled them.
  Their bindings get the library's names in every rename mode, each module gets a comment such
  as `// core-js 3.36–3.41: internals/well-known-symbol.js`, and `--report` lists the
  libraries found (#328, #350, #353, #374).
- Split modules are named after their library (`node_modules/<package>/<path>`), the bundle's
  own module path or their main export instead of a minified name (#377), and the text report
  keeps library modules apart from the app's own (#383).
- Rollup commonjs wrappers: the `requireX()`/`hasRequiredX` lazy wrappers in their terser,
  esbuild and swc forms, rolldown's `__commonJSMin` factories and the commonjs interop helpers
  are named in every rename mode (#296); with `--split-hoisted` each wrapper becomes its own
  module (#300); under `--rename smart` a wrapper call's result is named after the module it
  returns (#311).
- More `--rename smart` evidence: the property a value is read from or stored under,
  constructors, element ids, selectors and storage keys, event and timer callbacks, `fetch`
  responses, boolean returners, PascalCase for functions only used with `new`, and parameter
  names every call site agrees on (#290); long hex tokens it has evidence for (#301).
- `--rename smart` names parameters from how the body uses them (`arr`, `str`, `promise`,
  `event`, `Ctor` for one used with `new`) or from the parameter they are passed on to,
  functions from what they return, call results from their callee, values from the property
  they are read from, and `const v = this` as `self`. A value is never named after a verb such
  as `get` or `mul`, and a reassigned binding no longer keeps its first value's name (#500,
  #501, #502).
- `--modern <baseline>` (opt-in) removes core-js polyfills of features native in an ES year
  (es2017 to es2024) or a list of engines, and turns calls of the core-js helpers left into the
  native form (#317, #374).
- `--split-assume-modules` (with `--split-hoisted`) splits Rollup iife bundles as ES modules,
  also inside an outer wrapper function, and infers module boundaries inside a Rollup entry.
  The tree is meant for reading and for running in node; it does not keep
  `document.currentScript`, classic-script load timing or sloppy top-level behaviour
  (#325, #333, #336). `--split-hoisted` also splits scope-hoisted ES module bundles (#313).
- `--types` (experimental, opt-in) annotates, as JSDoc or TypeScript, only the types that hold
  for every value on every run (#375, #403, #407).
- Unpack: webpack 4 and 5 entries together with the chunks they load (`import()`,
  `splitChunks`, `runtimeChunk`) (#323); webpack's eval devtools, by inlining direct `eval`
  layers that behave the same in place (#305); rolldown and Vite 8 bundles (#299); esbuild and
  bun `--splitting` entries whose helpers live in a shared chunk (#327); esbuild, bun and
  Parcel bundles that other tools reshaped (#306); webpack 4 modules that read the module
  polyfill (#358, #368).
- Untranspile: optional chains lowered with a loose `== null` test (#302), default parameters
  behind Babel's leading declarations (#284), and helper versions from pinned Babel 6 to 8,
  tsc 3.9 to 7.0, swc and esbuild releases (#294, #312). Under `--unsafe`: `for … of` loops
  from Babel's iterator helper, TypeScript's `__values` and the inline iterator protocol
  (#318, #320, #326), Babel regenerator generators and async functions (#324), `super`
  properties (#326), and a `'use strict'` that protection code had pushed out of place (#312).
- Unminify moves a bare `var` to its first use or makes it the declaration (#288, #351), and
  var-to-let also converts vars that later closures read (#319).
- Deobfuscate: javascript-obfuscator applied two to four times in a row (#412) and its
  browser-no-eval and service-worker targets (#424, #442); layers built from array and object
  conversions or a constructor chain (#287). A bytecode interpreter loop beside its bytecode
  gets a report note (#298).
- When the default lane leaves a string array undecoded because the program may replace a
  built-in, one warning (also on stderr) says to rerun with `--unsafe` (#289).
- Playground: the settings the CLI had and it did not (modern, split hoisted, assume modules,
  inline source maps, budgets) (#360); opt-in library names with a libraries panel and folded
  library modules (#286, #330, #342, #345); live run progress (#342); editor themes, a site
  theme and GitHub Dark as the dark default (#367, #372, #379). The output scrollbar stays in
  its pane on wide lines (#344).

### Changed

- Krunker 10.0.7 reads much closer to its source: under `--unsafe`, 444 Babel classes become
  `class` again (none in 0.5.0) (#312), optional-chain rewrites go from 94 to 208 (#302), the
  `requireX` wrapper names are spread to the values they return (#311), and the walls of bare
  `var` at the top of functions are gone (#351). With `--rename smart`, names of two characters
  or fewer fall from 35% to 27% of its bindings (#500, #501, #502).
- The default lane keeps every function and class name (#399) and never renames a classic
  script's top-level bindings (#385).
- The playground finds refusal places in one pass per line and lists each place once, capped
  at 1,000 (game3.js: 80 s and a 5.8 MB report before) (#339, #341); language features work on
  outputs up to 32 MiB (#295). Deep control-flow nests and the init-order scan cost less
  (#283, #293).
- The playground takes inputs nesting up to 1,532 units deep instead of passing through
  those over 661, so Krunker 3.2.1 and 3.2.4 run there as in the CLI (#304).
- New release checks: a bundle-variant matrix over webpack, Rollup, Vite, rolldown, esbuild,
  bun and Parcel versions (#297), outputs of obfuscators other than javascript-obfuscator
  (#285), and the javascript-obfuscator option sweep: every option combination, also applied
  two and three times over (#444). `RELEASING.md` lists the matrices to run before a release
  (#348).
- `docs/known-divergences` states the default-lane premise for reading a function's caller
  (#415), the `--unsafe` premise for writes to decoder names (#428), and that no
  `Object.prototype` property may be named like a module id or request (#386).
- Pull requests link their playground preview (#370).

### Fixed

#### Default lane soundness

- The check for a patched built-in is an allow-list of safe forms and fails closed by
  structure: method results, sloppy `this`, timers on any receiver, code-runner modules,
  window-alias writes, escaping strict functions, numeric keys, RegExp statics and nested
  objects' built-ins are judged, and only literal keys are trusted (#356, #359, #363, #418,
  #419, #422, #425, #434, #447, #454, #459, #463, #473). Such programs keep their decoder
  calls.
- Every route to a code runner (`eval` however it is bound, `Function`, code text that may
  hand back a runner, reflective readers and writers) is closed by an allow-list (#390, #405,
  #409, #413, #414, #421, #432), and uses of the global object and namespaces are judged
  against a closed list of safe forms (#423, #437, #453, #457).
- When several inputs run together, a name counts as shared only when another input may reach
  it, and shared inputs, foreign values and built-in names another input declares are judged
  across all of them (#331, #381, #388, #445, #462, #465). Getter, descriptor and
  `Proxy` copies carry their source into these checks (#435).
- Top-level decoder aliases and wrappers are judged by the global reach check, and machinery
  names on shared globals stay under observation (#427, #436). Self-defending code is kept
  when a built-in it calls is used as a value or its check would see a reprinted function,
  and only obfuscator.io's own call controller shape is removed (#308, #337, #417, #426,
  #431, #433). Console silencing and debug-protection timers are kept together, and the
  default lane keeps its output when only some protection layers can be removed (#443, #448).
- Decoding refuses or keeps more shapes it cannot prove: a stateful decoder unit where any call
  throws, a decoder that rewrites itself or is written outside its body, memoised calls that
  touched the memo, string-array wraps in loops or over non-plain bindings, Annex B block
  functions and lexical aliases in folds, method calls on assembled objects and optional calls
  in dead-branch proofs, and the meaning of statements a cookie or checksum wrap moves (#450,
  #458, #460, #466, #467, #468, #471, #472, #483, #484, #486, #487, #488, #489, #490, #491,
  #492, #493, #494).
- A lazy decoder's aliases are replaced only when its inner function behaves like a fresh call
  of the outer one and every copy of the decoder goes into a binding that is only called and
  that no parameter, export, `eval`, `with` or other input sees; any other copy keeps every
  alias (#497, #499, #503, #505).

#### Decoding coverage

- Layered and re-obfuscated javascript-obfuscator output decodes much further, mostly under
  `--unsafe`: detection and decoding run again until a round removes nothing, with refusals
  and source maps carried across rounds (#441, #446, #474); layered stateful units, string arrays
  hidden by later layers and dead-code copies, inlined rotators and inner-decoder calls
  (#438, #440, #452, #461, #470, #481); debug protection, console disabling, call controllers
  and self-defending that later layers kept or moved into decoders and wrappers (#449, #455,
  #469, #475, #476, #478, #480, #485); control-flow objects that hide the decoder, alias each
  other, form cycles or escape only in dead branches (#439, #456, #464, #477, #479, #482);
  nested objects used only in dead branches (#451, #456). Earlier fixes: a literal
  control-flow nest's inner call (#309), storage objects that escape only in dead code (#292)
  and a minified decoder beside its rotator (#376).

#### Unpack

- Unpack refuses more bundles the written tree would run differently: browserify bundles
  whose `require` is redeclared, renamed or unlinkable, or whose requests or host values the
  written files answer differently (#310, #316, #335, #384, #387, #393, #408); webpack shapes
  a merged tree runs differently (#338, #361, #382); every bundle kind on a `.caller` or
  `.arguments` read (#365); a split where a module could see its caller (#391); host
  `require`, `import()` and node's loader outside an allow-list (#401). Strictness, early
  errors, node's module goal and UMD `define` follow the source (#395, #398, #406, #416).
- Because a factory may now use the host's `require` only with `typeof` or a literal request
  (#393), the obfuscated webpack apps whose code aliases it (`const r = require`) are no longer
  unpacked under `--unsafe`: 20 obf-matrix webpack cells keep the bundle packed.
- `--split-hoisted` no longer splits a webpack runtime chunk (#307), and real strict webpack
  5 bundles split again (#397). Factory parameters are renamed with every same-named binding
  moved aside (#410), twice-declared functions and setter parameters work in assumed-module
  runs (#347), and factories with a closed `eval` unpack (#354). When a bundle leaves some
  inputs out, each is written under its own name (#291).

#### Unminify, untranspile and rename

- Names: `NamedEvaluation` names survive every naming-slot rewrite (#362); a function assigned
  to a parenthesised name stays unnamed (#349); catch parameters, catch vars and Annex B block
  functions keep their bindings (#400, #402, #420, #430); rename keeps names that code text
  spells, `with` and `eval` see or computed keys and reflection read (#352, #378, #389, #394,
  #411).
- Unminify keeps a `var` a `var` when a catch body redeclares it or beside a direct `eval`
  under `--unsafe` (#303, #396), and splits a function out of a sequence only when no name is
  read (#314). Lexical untranspile, layer inlining and `--modern` close the gaps their reviews
  found (#332, #340, #343). Further review findings on eval, `with`, class awaits, script
  globals and Annex B hoists are fixed (#334, #346, #355, #364, #369, #380, #392, #404).
- A shorthand property keeps its key when rename, unpack, inlining or decoding changes its
  value, so `({x} = o)` and `{__proto__}` keep their meaning, and `__assign` over a literal with
  a `__proto__` key is refused (#496, #498, #504).

### Known gaps

The javascript-obfuscator sweep decodes every single-layer case fully in both lanes (655 of
655). Over all 2,189 run cases, the default lane gives no wrong output and `--unsafe` fully
decodes 2,180. The nine left are multi-layer (re-obfuscated) inputs that keep machinery under
`--unsafe`: a web of about 30 control-flow objects whose escapes depend on each other (pw038-n3,
console disabling left); a debug interval recognised only after the rotator is refused
(pw023-m3, debug protection left; a second run decodes it); decoder aliases read before their
declaration or a decoder used other than as a callee (rnd001-m3, pw039-m3 twice; the functions
case prints differently); a later layer's `renameProperties` or control-flow flattening inside
the console-disable callback (pw035-m3, pw038-n2); and a stateful decoder whose call throws in
the first pass (rnd022-m3, rnd031-n3). On all nine the default lane prints what the obfuscated
input prints, and pw035-m3 and rnd031-n3 also print like the source under `--unsafe`. Outside
the sweep, a dead-code copy that calls the wrapper with a bad index leaves the string array
under `--unsafe` (the default lane prints like node).

Two hand-written shapes found in the last review round are not fixed yet. A classic script
that copies the lazy decoder as `function t() {}; t = d`, an Annex B block function, a
`for (var t = d; …)` init, a labelled assignment or `var t = t0.k`, and reads the copy back
through `this.t` or `globalThis`, still has its alias calls redirected, so the copy compares
equal to the decoder where node says it does not (both lanes; `var t = d` is right). In a
multi-input run under `--unsafe`, a whole-program `eval` layer is replaced at the top level,
so its `let`, `const` and `class` become script bindings that another input can clash with or
read. No javascript-obfuscator output in the sweep has either shape.

## [0.5.0] - 2026-11-12

There is no 0.4.0: its planned scope ships in this release. Most of the work is a soundness
review of the default lane, so some inputs that decoded in 0.3.1 now keep their decoder calls
(with a note) where the rewrite could have changed what the program does. `--unsafe` keeps
the rewrites webcrack makes.

### Added

- Memory and time budgets: `--max-memory` (default 4 GiB; 1 GiB in the wasm build) and
  `--timeout`, also as library options. An input that reaches a budget keeps the output so far
  or is passed through unchanged, and `--report` shows the budget and the memory peak. Only
  processing counts, not a slow reader of the output or `--fetch-wasm` (#182, #204, #236).
- `--source-map` writes a source map from the output back to the input, beside every written
  file or inline, one per unpacked module; `--input-source-map` maps through the input's own
  map. The library has `Options::source_map`, the wasm build `RunOutput.source_map`. The code
  is byte-identical with and without it (#186, #194, #261).
- `--rename smart`, evidence-based names that keep program behaviour: machine-made bindings are
  named from what the code shows (loop counters, callback parameters, `catch`, `require` and
  `import`, destructured keys, the `createElement` tag and the like), under the same soundness
  guards as the other rename modes. The playground offers it too (#279).
- One step pool per input for string-array decoding (32 times the per-decode fuel, or 2,000
  steps per input byte if larger). Once it is spent the remaining decoders stay encoded with a
  note, so a file of many spinning decoders no longer runs for hours (#225).
- Wasm glue naming: Emscripten imports of a module without a name section are named from the
  library shape and signature (#153); wasm files loaded through ES module `import`, `import()`
  or `export ... from` are listed (#160); a minified wasm-bindgen wrapper takes the name of the
  export it calls (#161); bindgen glue in a webpack 4 or 5 bundle that reaches its module
  through `import * as wasm` is named (#170).

### Changed

- Large string-array bundles deobfuscate about five times faster under `--unsafe` (a 6 MB
  Krunker build: 98 s to 20 s), with the same output (#144). Running the inline-atob RC4
  decoder natively (#156, #169), interpreter tweaks (#162) and wrapper-only rounds (#168) take
  further instructions off.
- Costs that grew quadratically or worse are gone, with the same output: patch checks per use
  and webpack 4 module ids (#203), many flattened storage objects (#179), alias flows (#212),
  fresh names, kept rotations and strictness lookups (#218), array alias chains (#221), the
  memo monitor (#222), else-if ladders, pure-call nests and method chains (#239), decoder
  machinery removal (#251), method calls on one variable (#264) and many string arrays in one
  file (#205). The alias check holds one copy of each decoded text (#253).
- Unminify drops empty statements from statement lists (#141).
- The playground's language features work on outputs up to 16 MiB, up from 12 MiB (#241).
- `docs/known-divergences/deobfuscate.md` lists the shapes where the default lane still does
  not take a value for the global object (#281).
- `docs/known-divergences/limits.md` says that regex backtracking memory is outside the heap
  budget (#272).
- CI runs the test suite in four parallel shards (#278). A release runs only from a commit on
  `main` whose CI passed, and every workflow action is pinned to a commit (#172).

### Fixed

#### Default lane soundness

- The checks for a patched built-in or a reach of the global object see more: a script without
  `"use strict"` (#187), a sloppy function's `this` (#231), a built-in reached through a value
  or code run from text (#220), the string and RegExp hooks such as `Symbol.split` (#214),
  `Reflect.set` receivers and parameter writes visible through `arguments` (#247), arrays or
  spreads as keys, object fields, `create`, `bind` and `import()` of an unknown URL (#250),
  the whole function a `Function` call builds (#210), names bound more than once (#230), a
  sloppy block function as a write to its `var` (#209, #259), program text handed to the DOM
  (#206), a `delete` through an optional chain (#219), and frame keys built at run time,
  reflective reads and code text (#270). Such programs keep their decoder calls.
- A string array is no longer decoded when the program may replace a built-in through an
  element of a host call's result or through a function the `Function` constructor builds
  from code text (#280).
- Decoder calls are not rewritten when an argument is written conditionally or twice, a sloppy
  block function shares a name, or the wrapper is async, a generator or has non-plain
  parameters; this fixes a wrong RC4 key on uglify output (#235). A call with a ternary
  argument is decoded only when every branch decodes (#276).
- Memo decoders that read another call's memo entry are refused (#143). Self-rewriting
  templates, init gates and rotator helpers are proven instead of assumed (#193).
- The string-array recognisers rewrite only shapes they can prove (#191), and six passes order
  their decisions by tree position instead of source position (#197).
- Control-flow unflattening leaves a dispatcher as written when its counter does not start at
  zero, its counter or order array is declared again, shares a name with a block function, can
  be reached by a direct `eval` or is a script global. Block-scoped declarations are not
  lifted across cases, an indirect `eval` stays indirect, a storage object declared twice is
  not inlined and statement order comes from the tree (#179, #245).
- The self-defending call controller and debug protection are removed only when the code is
  the obfuscator's own; `merge-object-assignments` folds only values that cannot throw or run
  code; `evaluate-globals` leaves `atob`, `unescape` and `decodeURI(Component)` alone when the
  program may replace them (#202).
- An `eval` layer is not peeled when its code can reach `Object.defineProperty`, `Reflect` or
  the global object (#233), and the constant folder no longer reads properties it does not
  model as `undefined` (#198).
- Code a pass copies into the program is resolved where it lands, so later passes no longer
  misread or misrename it (#256).
- When several scripts are processed together, a top-level binding another input uses or
  redeclares is not inlined, removed or renamed (#268).
- Functions are not turned into arrows or given default parameters when the program may read
  their `.arguments` or `.caller` (#232, #270).
- A stripped `function anonymous(...)` shell whose body declares names is printed inside a
  called function instead of making them globals (#163); async and generator shells are kept
  (#197).
- Control-flow object calls nested more than 256 deep are left in place with a note (#252);
  hostile parameter and domain-lock shapes no longer make the global-reach check run for
  minutes (#234); a long `!` or `typeof` chain is linear (#215).
- game.js no longer needs about 100 MB more memory than in 0.3.1 (#260).

#### Decoding coverage

- More javascript-obfuscator output decodes: plain arrays of 0.x to 2.18 that only look
  reachable through the global object (74 more version-matrix cells in the default lane)
  (#165); `arguments`-memo decoders (#147, #148, #150); arrow rotators inside declarations
  (#151); inline rotator loops (#152); an array alias reused as a temporary (#164); minified
  webpack 4 bootstraps in the safe lane (#171, #195, #199); domain locks with split strings,
  opaque tests, storage objects, chained forwarders or a reused key variable (#142, #145,
  #154, #157, #166); a for-in over the global object that only reads names (#145). Under
  `--unsafe`, the minified atob set-up (#155) and the self-defending states class (#167).
- A function holding an inline rotator loop beside other code is no longer removed as decoder
  machinery, which left the output empty (#146).
- Wrapper calls terser folded into a sequence before a concatenation (#274), a wrapper declared
  as a block function (#267) and member reads into a function-local object (#265) decode or
  merge again.
- The evaluator follows the language for loop variables after `for-in`/`for-of`, `const`
  assignment, `lastIndex`, `"@@toPrimitive"` and `toJSON`, and refuses parameter defaults that
  read their own or later parameters (#184). Replace expansions, key enumeration, `switch`
  comparisons and regexp work are charged to the budgets (#229).

#### Unpack

- Bundles are unpacked only when their runtime is proven: webpack (#185, #249), Parcel and
  Metro (#192, #200, #227, #240), esbuild (#174, #211), UMD, Bun, Turbopack and Closure
  (#223). Otherwise nothing is written and a note says why.
- browserify requires link through each module's dependency map (#190, #226); a bare
  specifier is written only where node resolves it to the target (#181); esbuild runtime
  bindings stay live (#174); webpack's `require.n` becomes `x.default` only for a proven
  harmony module, and a local `require` is left alone (#178); Parcel and Turbopack chunks link
  only where their loader loads them (#237).
- Statements that read the bundle's `this`, `new.target`, `import.meta` and the like stay out
  of `_runtime/*.js` (#201); a module that declares `require`, `module` or `exports` itself
  gets that binding renamed (#238); `--split-hoisted` uses linear memory and stops cleanly on
  a budget (#216); an arrow factory that uses the bundle's `this` is refused (#226).

#### Unminify, untranspile and rename

- Unminify no longer changes meaning in five positions (#176), merges a repeated operand into
  `??`, `?.`, `||=` or `??=` only when one read is the same (#188, #228), rewrites
  `JSON.parse` and array-callback `!!` only while the built-ins are intact (#183), keeps
  default-parameter guards that mean something else (#189), keeps merged template text valid
  (#207) and keeps spans, inlining and numeric keys right (#213).
- Untranspile identifies a helper by a SHA-256 digest and trusts it only where its binding
  provably holds it (#257). `--unsafe` class and async recovery is fixed in several shapes,
  and TypeScript's `__awaiter(void 0, …)` converts (#246). With `--unsafe`, JSX hoists keep
  evaluation order (#262).
- `--rename` keeps the bindings a direct `eval` or a `with` body can see (#177) and those that
  hoisting, function names, `.name` reads or host globals such as `status` depend on (#208),
  and no longer slows down quadratically (#266).

#### Output, CLI and wasm

- `-o DIR` never replaces an existing file or an input, refuses `$HOME` (and the Windows home
  directory), the root and the current directory, gives unsafe module ids generated names and
  reports a module file it cannot write instead of stopping (#173, #224, #244).
- Text from the input is printed with control and text-direction characters escaped in
  diagnostics, reports and banners (#255); printed code writes hidden characters in literals
  and comments as escapes (#217).
- Files without semicolons are no longer refused as nesting too deep, and chains of tagged
  templates count as nesting (#175).
- Wasm glue names found in a bundle module also apply to the combined output (#158); script
  globals and Annex B names in the glue are kept and a wasm literal is replaced by its path only
  where it is passed to `fetch` (#242); the wasm `run()` entry starts the budget clock (#244).
- Playground: hostile link fragments no longer stop the page and big results stay responsive
  (#248); budget and unpack diagnostics are labelled (#254); a fetched wasm body is capped while
  it is read, and a wasm panic gives exit code 1 (#269).

### Security

- `--fetch-wasm` is bounded (16 modules, 64 MiB, 120 s, three redirects) and contacts no
  loopback, private or reserved address unless `--fetch-wasm-local` is given; each URL is
  printed first. `--wasm-base` is joined like a browser joins it, and an internal error in the
  wasm step no longer ends the run (#180).
- `--input-source-map` cannot point the written map outside `input-map:///` through its
  `sourceRoot` (#261).
- The playground sends its Content-Security-Policy as a header with `frame-ancestors 'none'`
  and related directives, and checks a wasm URL the way the CLI does before fetching it (#258,
  #273). Release builds no longer restore the cache ordinary pushes write (#258).

## [0.3.1] - 2026-11-09

### Added

- The obfuscator option and version matrices file a cell under a named refusal when any later
  note names one, also behind "no string array found" in the option matrix and behind kept
  machinery, instead of calling it an unexplained miss.

- The matrices also name a decoder wrapper left in place because it is declared in a block
  (`wrapper-binding-unstable`) and a decode that bails on a const the evaluator cannot prove is
  initialised (`decoder-reads-tdz-binding`).

- Top-level calls to a small local function that updates top-level state are folded in the
  default lane when every argument is a literal: `console[test(2)](test(0), test(1), counter)`
  becomes `console.log("hello", "world", 3)`, and the function and its state are removed. The
  calls are run in evaluation order, and the fold is refused when anything else can see the
  function or the state (another function, a value use, the global object, code text).

- A javascript-obfuscator version matrix (`fixtures/obfuscator-versions`, run with
  `cargo xtask obf-options --dir fixtures/obfuscator-versions`): 723 cells over twenty releases
  from 0.10.2 to 5.9.1, string array options, top-level/IIFE/webpack 4 containers and uglify-js or
  terser after obfuscation. Its `EXPECT` records today's results, most of them misses on releases
  before 2.19.

- The version matrix files a cell whose plain string array is refused because code may reach it
  by name through the global object as that refusal (`legacy-array-reached`), not as a missed
  string array.

### Changed

- The safe lane knows which of the program's own functions a call target may hold, through
  bindings, the arguments of known call sites and returned functions. A call such as
  `memo(fn)`'s `fn(key)` no longer counts as handing `key` to outside code when every value of
  `fn` is a function of the program. A parameter of a top-level function in a classic script still
  counts as outside, since another script may call that function, unless the call passes only
  values the same outside caller supplied.
- `join` on the result of `await Promise.all(…)` or `await Promise.allSettled(…)` counts as a
  string, so printing it does not keep the decoder machinery. This holds while `Promise` is the
  built-in and no write may have the key `Promise`, `all`, `allSettled`, `then`, `constructor`
  or `join`.

### Fixed

- A run no longer depends on what ran before it on the same thread. Flags set while decoding one
  program (a decoder call with non-literal arguments seen, a constant retry requested, a pending
  write-only sweep, a lifted plain array, the per-unit alias refusals, the kept init order) are
  cleared at the start of every input, so the library and the matrix tests give the same result
  as a fresh process; before, a 4.2.2 cell decoded in the default lane only after some other
  programs had run.

- A kept cookie self-defending guard in the minified forms uglify-js and terser leave (the holder
  object carries `updateCookie` itself: block holder, `(h = {...}).updateCookie()` or
  `(o = (h = {...}).updateCookie())`) has its `removeCookie` printed on one line, so a refused
  program no longer fails its own check and runs out of memory after reformatting.

- Self-defending code inlined into a function as `(function (e, o) {...})(this, () => {...})()`
  after a hoisted `t = true` flag is removed like the declared controller form.
- A proxy object assigned before its `var` (`u = {Kmtil: function (r, n) { return r(n) }}; var u;`,
  as uglify-js leaves it in webpack modules) is declared where it is assigned, and terser's
  `let p; ... (p = {TCjgg: function (t, r) { return t + r }}).TCjgg(p.TCjgg(a, b), c)` is declared
  with its object when every other read of `p` is in that call's arguments, so the proxy calls
  inline.
- A cookie rotator in a block that rotates the array itself (no alias), and whose block `var` is
  shared with a later `var` of the same function, is wrapped back into a rotator when the later
  code overwrites that `var` before reading it.

- A string array inside a function decodes when uglify-js left its checksum loop behind the
  hoisted decoder and its aliases (`let t = [...], n = r; function r(e) {...} for (var x = t, e = r;;)
  try {...}`): the loop is wrapped back into a rotator and the declarations around it stay where
  they are. An array alias that the rotator only uses for `push` and `shift` is resolved, and an
  alias is resolved when the array's name means the array at every read of the alias, instead of
  only when the name is unique in the program (a block function sharing the name still refuses).

- javascript-obfuscator 5.x decoders minified by terser decode: the memo proof now accepts the
  index shift written as `t -= 0`, and a base64 helper's own locals no longer count as reads of the
  decoder's second parameter when they share its name.

- A decoder argument whose local is assigned from never-written literal bindings (terser's
  `o = -E, W = U, dec(o - -331, W)` with `const E = 362` and `var U = ...` at the top of the
  bundle) decodes: those bindings are inlined first, under the same initialisation-order proof as
  a constant read directly by a decoder call. uglify-js's `n = (n = -1048) - -688` is read as the
  literal arithmetic it is.

- A decoder argument read from a local is no longer replaced by an earlier literal assignment when
  the local is written again by its own declaration's initialiser, a later `var` with an
  initialiser, a destructuring declaration, a `for (var ... in/of)` head or a sloppy-mode block
  function: `var t = a[(t = -937, d(t))](0); f(t)` replaced the later `t` with `-937` in both lanes.
  Chained literal writes such as `e = t = -937` now count as literal assignments of both locals.

- The dead-code pass folds a string-literal comparison on the left of `&&` or `||`
  (`"mVBnO" === "mVBnO" && !f.o(x, e) && ...`, as uglify-js writes injected dead code), as it
  already did for `if` and `?:`, and drops one that cannot change the result from the middle or
  the end of a chain (`a && "SedNn" === "SedNn" && b`, `if (a && "x" === "x")`). A member read
  it would hand to a call is still kept.

- A decoder wrapper that reads a literal `const` of its own function (terser keeps
  `const C = "0x396"; function g(n, x, e) { return dec(e - -C, n) }` beside the rotator) gets the
  literal, so the rotator and the calls through the wrapper decode. Only reads of a const that is
  never written are replaced, and only when every use of the wrapper comes after the const's
  declaration in the same function.

- The default lane no longer decodes when the program may replace a built-in the unit's decoders
  or rotator use through a variable, parameter, `this` or computed object that can hold it
  (`var P = Array.prototype; P.shift = f`, `Object.defineProperty(P, "shift", ...)`, an aliased
  `Array`, `[].__proto__`). Before, such programs printed wrong strings. The refusal names the
  write's line and column; `--unsafe` assumes the built-ins are untouched and still decodes.
  Bundles that pass prototypes through unknown calls, such as core-js polyfills next to
  javascript-obfuscator's self-defending code, are now refused by default and need `--unsafe`. A
  definer call whose keys are all literal and none of them used does not refuse. A function an IIFE returns
  binds its parameters at the calls of the variable it is stored in, a call whose decoder argument
  decodes is a string, and `fn.apply(...)` / `fn.call(...)` on a parameter that only holds program
  functions is not a definer call unless the program stores a definer under such a key.

- The dead-code pass now also folds a constant-test conditional whose chosen branch is a member
  read (`"ab" === "cd" ? module.x : d[x]`), as dead-code injection leaves them inside functions;
  it still keeps the conditional when it is called or used as a template tag, where folding would
  change `this`.

- After decoding, assignments of literals to a local that nothing reads any more are dropped from
  the comma sequences that held them (uglify-js and terser leave `obj[e = 353, t = 356, dec(...)]`
  when they inline a decoder wrapper), together with the local's empty declaration, so the proxy
  object around them can be inlined. A `let` assigned before its declaration runs is left alone.

- Decoder wrappers that pass the decoder a single argument (terser drops the unused second one:
  `function l(n, t, e, o, r) { return i(t - -494) }`) are inlined like two-argument ones, and a
  wrapper called where it is written (`function (n, t) { return i(t - 1) }(0, 2)`) is inlined
  whenever decoding saw a decoder call with non-literal arguments, not only after a plain array
  was lifted.

- A plain string array inside a function or webpack module whose decoder is a function
  declaration is decoded when nothing runs before the array in that function body; only code
  in the same body can call the hoisted decoder before the array exists.

- A string array rotator inside a function is no longer run with the standard `push`, `shift`
  or `parseInt` when the program replaces one of them: code before the function call may have
  done so, so the default lane now judges the rotator's built-ins like the decoders' ones.

- The default lane also rotates a plain string array inside a function or webpack module ahead
  of time when nothing runs before it in that function body and no write in the program can
  replace a built-in its rotator uses (`push`, `shift`, and for the cookie rotator its regular
  expression and `toString` calls); otherwise the array is left undecoded with a note.

- Old javascript-obfuscator rotators whose count or checksum target is written as literal
  arithmetic (the `numbersToExpressions` option, e.g. `0xdd7*-0x1+-0x542*-0x2+0x1`) are recognised.

- The readable self-defending cookie rotator of javascript-obfuscator 0.16 to 2.9 (a named guard
  function, `if (!check) ... else if (check) ...`, and a count passed through the rotator's
  parameter) is recognised like the compact one: the rotation is applied only when the guard's
  format check passes on the text of `removeCookie`.

- Inside a function, terser folds the old counting rotator into its caller as
  `e = arr, n = 107, function (n) { for (; --n;) e.push(e.shift()); }(++n)`. That form is
  recognised when the two variables are declared with `var` in the same body and used nowhere
  else, and their now unused declarations are removed. A bare `var x;` before an array no longer
  counts as code running before it.

- uglify-js turns the same rotator into a loop, `for (var x = arr, n = 107; --n;) x.push(x.shift())`,
  sometimes declaring the array in the loop head. That loop is recognised under the same
  conditions, and a few bare `var` statements between the array and an assigned rotator are
  skipped.

- A function declaration that decodes a plain array is also found when it comes before the array,
  as uglify-js hoists it; it is used only when nothing runs before the array in that body.

- uglify-js also inlines the checksum rotator of javascript-obfuscator 2.10 and later into a bare
  `for (;;) { try { ... } catch (e) { ... } }` loop after aliases of the array and the decoder.
  The loop and the aliases only it uses are wrapped back into the rotator function. A checksum
  rotator whose parameter reuses the array's name is accepted too.

- uglify-js folds a plain string array into the head of the next `for (var ...)` loop
  (`for (var e = ["..."], x = [o("0x1")], l = 0; ...)`). When a function beside the loop reads
  the array, the leading array declarations are moved in front of the loop, so the array is found.

- terser inlines a decoder that is called once into its call site, either as a function called in
  place (`console[function (n) { return f[n -= 0]; }("0x0")]`) or as a sequence through a variable
  (`var c; console[(c = "0x0", f[c -= 0])]`). Inside a function, such a site is turned back into a
  decoder declared beside the array; the sequence form only when the variable is a `var` of that
  function used nowhere else.

- uglify-js and terser also inline the cookie rotator of old javascript-obfuscator releases into a
  function body: the array alias `n = arr`, the countdown function (hoisted, or assigned as
  `i = function (e) {...}`) and the `(h = {...}).updateCookie() ? ...` choice, terser's
  `(o = (h = {...}).updateCookie()) ? o ? ... : ... : ...` form, or uglify's block holder. When
  only code that does not run sits between the array and the alias, and the alias, the countdown
  function and the holder are used nowhere else, they are wrapped back into the rotator function
  right after the array. terser's reader that keeps the cookie lookup in a new variable is read
  too.

- A decoder wrapper with a single parameter (`function w(x) { return b(x); }`) is inlined like
  other wrappers.

- Output that keeps javascript-obfuscator's self-defending code (for example Krunker 3.2.x in the
  default lane, where the string array stays undecoded) no longer hangs when it runs. The cookie
  rotator's `removeCookie` function, a call controller built and called in one expression or inside
  a comma sequence, and a guarded function that opens with a wrapper variable are printed on one
  line, so the checks that read their source pass as they did on the input.

- String arrays, decoders and wrappers declared with `let` or `const` (javascript-obfuscator 0.22
  and later reuse the program's declaration kind) are found like `var` ones; a lexical array keeps
  a lexical binding when it is lifted. Machinery bound by `var`, `let` or `const` that may be called
  before its declaration runs, or a `const` that code assigns to, is left undecoded, since both
  throw.

- Plain string arrays rotated by the parseInt checksum rotator (javascript-obfuscator 2.10 to
  2.18) are decoded: the array is lifted into the array-function form the later releases use, a
  self-reassigning decoder reads it through a local alias as they do, and the rotator itself is
  still proven and run. A decoder or array bound by `var`, `let` or `const` to a function
  expression before the rotator now counts as set when the rotator runs. A function decoder of a
  plain array is left alone when code runs before the array's declaration.

- Plain string arrays whose machinery was minified by uglify-js or terser after obfuscation were
  not found: rotators written as arrow functions, the counting loop inlined into the rotator
  (`for (var r = N; --r;)`), the checksum inlined into a one-parameter rotator, the rotator
  joined to the decoder's declaration with a comma, and decoders of the form
  `return (d = function (...) {...})(a, b)` or `return a = +a, arr[a]`. These are now put back
  into the form the unminified builds use before the array is lifted. A refused plain array now
  keeps its reason note when other passes changed the program in the same run.

- A decoder call whose argument is a function parameter set to a literal just before the call
  (`(e = 1197, dec(363, e))`, as uglify-js leaves inlined wrappers) is decoded like one on a
  local variable; a parameter the function's `arguments` object can alias is left alone.

- Self-defending call controllers minified by uglify-js or terser are removed like the unminified
  ones: an arrow controller called where it is built (`(() => {...})()(this, cb)`), a controller
  inlined into its caller with its flag set beside it (`o = !0; var o, r = (n, t) => {...}`), and a
  guarded function that declares its result before assigning it.

- Self-defending cookie rotators minified by uglify-js (the counting function declared inside the
  rotator, the holder assigned in the test or built in a block, the count set through an alias)
  or by terser (an unused literal declaration, a `var` after the reader's return) are read like
  the unminified ones: the rotation is applied only when the removal text passes the format check.

- `--unsafe` also drops the lazy `atob` set-up of old base64 and rc4 decoders when a minifier
  inlined it into the decoder (`try { var n = Function(...)() } catch (t) { n = window }
  n.atob || (...)`, or `(r = (() => {...})()).atob || (...)`), when the variable that holds the
  global object is overwritten before anything reads it again.

- String arrays from old javascript-obfuscator builds (a plain `var a = [...]` with a counting
  rotator and a `var b = function (t, x) { ... a[t -= 0] ... }` decoder) were not found, and the
  run said `no string array found`. They are now decoded when the array is only read by its
  decoder; the default lane also needs the usual global-reach and patched-built-in checks to pass.
- `--unsafe` no longer refuses a top-level string array or decoder just because some string in
  the program spells its name; it refuses only when the name is reached through the global object
  or literal code text. Old builds with one-letter machinery names (`a`, `b`) now decode there,
  including the lazy `atob` set-up their base64 decoders install.
- Old-builder string arrays inside a webpack module or function, with a self-defending cookie
  rotator, rc4 decoders and wrappers in `for` heads or called in place, were not found. They
  now decode under `--unsafe`; the default lane decodes them when no rotation has to be applied.

## [0.3.0] - 2026-11-07

### Added

- `--wasm-check off|on|auto` (and Wasm check in the playground settings) decides whether the
  output is scanned for embedded wasm modules. The default is now `off`, which only notes when the
  output may hold one; `auto` extracts modules that have imports or exports, so feature-detect
  probes passed to `WebAssembly.validate` are left alone; `on` extracts every module it finds.
  Supplied and fetched modules work in every mode.
- Emscripten glue is named when its wasm module has no name section: an export wrapper
  (`_malloc = Module._malloc = exports.f`) takes the public key's name when the export is a
  function, the binding of the memory and table exports becomes `wasmMemory` and `wasmTable`,
  `Module.asm` counts as the exports holder, and the object handed to the instance as imports
  becomes `wasmImports`. Import functions whose minified names the module does not confirm stay
  unnamed.
- The names wasm glue gets in a webpack bundle's unpacked modules are also applied to the
  combined `deobfuscated.js`, each inside its own module function. If that copy does not hold the
  same bindings, a warning says so and it keeps the original names.
- wasm glue in a webpack bundle is named across modules: the functions an async or sync wasm
  module imports are renamed in the modules that export them, and the bindings that read its
  exports in the modules that import it, after the same check that every key and read exists in
  the supplied module. Webpack 5 bundles using `syncWebAssembly` now unpack.
- Unpack writes wasm modules embedded as base64, data URIs or byte arrays (wasm-bindgen,
  Emscripten `SINGLE_FILE`, webpack inline assets) to `wasm/*.wasm` beside the output and
  points the literal at that file. Each payload is checked for the `\0asm` header and a size
  limit, decoded statically and never run; its import and export names name the JS glue when
  they match it. Remote wasm (`fetch`, `new URL`, `locateFile`, webpack's hashed
  `.module.wasm`) is listed in the report with the name to supply it under; nothing is fetched.
- `--wasm-dir DIR` supplies wasm modules the input loads from elsewhere, matched by file name
  (hashed names included), and `--wasm NAME=PATH` overrides one. `--fetch-wasm` downloads the
  rest from absolute URLs, or relative ones against `--wasm-base URL`; without it nothing is
  fetched. A supplied or fetched module that does not cover the glue's imports and exports is
  reported and names nothing.
- The playground lists extracted wasm modules with a download button each. Dropping `.wasm`
  files on the page matches them to the modules the code loads by name. Each remote module can
  be fetched after a prompt naming its URL (relative ones ask for a base first); an "Always
  fetch wasm" setting, off by default and kept in the browser only, skips the prompt.

### Changed

- `dead-code` now also removes branches whose condition is a literal constant: `if (false)`, `if (1)`, `while (null)`, and the `?:`, `&&` and `||` forms of the same. It keeps `var` declarations of the removed code (without initialisers), leaves a dead branch with a function declaration in sloppy mode, and never touches a labelled statement or folds a member reference out from under a call, `typeof` or `delete`.
- Terser-minified stateful decoders (base64 and rc4) decode in the safe lane: `void 0 === D.k` (either
  side, strict or loose) counts as the init gate's undefined test when `void` takes a literal, and the
  reset and temporal dead zone checks resolve the decoder's locals by scope, so a helper reusing short
  names such as `n`, `f` or `a` no longer refuses the unit.
- Rounds that add or remove scopes and bindings patch the scope tables instead of rebuilding
  them, and references left on a removed binding resolve to the outer one: game.js runs about
  3 % fewer instructions with the same output.
- The default lane keeps the decoder machinery less often beside code that may hold the global
  object: calls to `JSON.parse`, `Math`, `Number`, `parseInt`, `Promise.all` and other intrinsics
  that neither print nor enumerate, and calls to `require` or to a required `path` or `url`, no
  longer count as observing its names. The last rests on a stated premise, see the README.
- The evaluator runs the obfuscator.io base64 and rc4 string-decoder loops natively, with the same step
  accounting and the same output; decoding costs less memory and time on inputs that use them.
- Unminify rounds after the first skip unchanged statements: about 6 % faster on large inputs.
- Unminify finishes the body an `if` rewrite builds in the same round, and `!` inverts nested
  comparisons at once: game.js needs 3 unminify rounds instead of 9, about 8 % fewer instructions.
- The playground worker keeps the decoded strings in one buffer while it runs, so the 10 MB sample peaks about 26 MiB lower (190 MiB instead of 216 MiB).
- The default lane's decode step budget grows with the distinct decoder calls a unit decodes
  (50 M plus 500 k a call, at most the 1 B `--unsafe` uses), so the high preset's rc4 strings
  no longer run out of steps.
- A decode unit whose string array, decoders, rotator and call arguments are unchanged since
  an earlier round reuses that round's decoded values instead of running again, so a high-preset
  unit that is decoded and then kept as written no longer decodes twice: about 30 % fewer decode
  steps on the high preset.
- The native rc4 decoder loops also run when unminify's prepare passes have already split the
  decoder's comma sequences into statements, which is how the pipeline sees them: the high
  preset needs about 84 % fewer instructions (7.0 s to 1.2 s for its ten samples), with the
  same output.
- oxc 0.157: output is unchanged; parsing and printing take about 12 % fewer instructions, and
  game.js about 3 % fewer overall.

### Fixed

- The default lane no longer replaces a decoder argument that reads a top-level script `var`,
  function or `let` by its literal when code that may hold the global object (`globalThis.k`,
  `window.k`, top-level `this.k`, `Reflect.set`, `Object.assign`, computed keys) or code from text
  may write that name; `var k; k = 1; globalThis.k = 2; d(k)` decoded with `1`. When such code may
  only observe the name, the declaration is kept. Modules and function-local bindings still decode.
- The default lane decodes a global string array whose function or decoder name is also spelled
  by a string in the program, such as webpack 4's `'a'` getter key under mangled names; whether
  code may reach the machinery by that name is now judged where the global object is reached,
  instead of refusing on any spelling. A spelling under a direct eval still refuses.
- The default lane no longer refuses an obfuscated webpack 4 or webpack 5 bundle because of its
  bootstrap: a module's `exports` and `module` are proven to be objects the bootstrap created, and
  an AMD factory that ignores `require` no longer leaves the bootstrap unproven. A setter on the
  module cache or a read of `require.c` still refuses.
- A header-only WebAssembly feature-detect (`new Uint8Array([0, 97, 115, 109, 1, 0, 0, 0])`)
  is no longer taken for an embedded module, and output holding a real one is parsed once, not
  twice, to extract it and name its glue (game.js about 5 % faster).
- The default lane no longer inlines a variable passed to a decoder from an assignment that a write
  in the same statement has replaced: `f(d(k), [k = 2][0], d(k))` printed the wrong string. A literal
  assigned earlier in the same sequence, call or block (`(k = 2, d(k))`, `w(1, (k = 5) - 2, d(k))`,
  as terser prints them) is now inlined where no other write can run between.
- A decoder alias declared after statements that run no code (`void 0;`, `{}`, `;`) is no longer
  refused as possibly read before its declaration; such statements cannot call the hoisted
  functions that read it.
- javascript-obfuscator output passed through terser decodes: a decoder that indexes the array call
  directly and a string array function that rewrites itself inside its return are now recognised.
  Such samples kept their string array.
- A decoder wrapper call whose arguments assign locals, as terser emits after a high preset
  (`w(1, (t = 5) - 2, t)`), is inlined with the assignments kept in order, in both lanes.
- The default lane decodes an ES module whose imports load only `node:path` or `node:url`; such
  an import runs no program code and touches no built-in, so where it sits beside the rotator no
  longer matters. Any other import still keeps the string array.
- An object literal before the rotator whose values are literals or hoisted functions
  (`var o = { k: f }`) is read as running no code, as the debug protection's holder is.
- Empty or inert blocks and expression statements that run no code (`{}`, `void 0;`) before
  the rotator no longer stop a string array from decoding.
- A string array whose array function, decoders and rotator all sit in one function body,
  such as a whole program wrapped in an IIFE, now decodes in both lanes.
- A rotator that calls the string array function by name once, as its first statement, and
  a rotator loop whose body is a bare `try` (both as terser prints them) are now trusted.
- Decoder aliases read inside the rotator, held in a one-property object, returned by an
  empty IIFE or wrapped in `(0, alias)` are inlined in both lanes, so their string arrays
  decode instead of being kept whole.
- The default lane decodes beside a getter or method of an object literal that only its own calls reach, which
  was taken for a hold on the global object through `this`.
- The default lane decodes javascript-obfuscator's domain lock: its scan of the global object's
  keys is proven unable to pick a name of the decoder machinery.
- The default lane reads the keys of an object built by keyed assignments and then aliased
  (javascript-obfuscator's transformObjectKeys) in a rest or spread, as it does for an object literal;
  such a rest was refused as one that may read any key. Its getters and methods, including the
  functions assigned to it, count as bound to it like an object literal's.
- The default lane decodes beside a `set` call on a local instance of a plain class (`v.set(x, y, z)` on
  `const v = new Vector3()`), which was taken for `Reflect.set` and refused, and beside a key write on
  `Object.assign({}, x)`, which was not taken for a fresh object.
- The default lane removes the decoder machinery beside `set`, `get`, `has`, `delete` and `add` calls on a
  fresh `Map`, `WeakMap`, `Set` or `WeakSet`, which were taken to observe the names of the global object
  passed to them.
- The default lane decodes beside a fresh `new Map()` or `new WeakMap()` that is read and written only
  through its own `get` and `set`; those calls were taken for `Reflect.get` and `Reflect.set` and refused.
- A decoder wrapper whose binding is written again, or a `var` wrapper called before its
  declaration runs, is no longer inlined; both printed the wrong value in the default lane.
- An alias of a decoder wrapper (`var k = wrapper`), and wrapper calls inside the rotator,
  are resolved, so string arrays reached only through such wrappers decode in both lanes.
- The default lane now removes base64- and RC4-encoded string arrays and their decoders where it
  already removed plain ones. A decoder's own cache no longer counts as code that may hold the
  global object.
- The default lane no longer refuses a decode because of an object rest or spread, or a Symbol-valued
  computed key, on an object created in the same unit; only what such a key can read is judged.
- The default lane decodes a string array when a key or code text is built from decoded strings, such as
  `String[d(1)](...)` or `Function(d(1) + d(2))`; these were refused as a possible patch of a built-in.
- A self-defending check is removed when a cleanup left bare `var x;` declarations inside its call
  controller. It survived, and once the output was reformatted its `(((.+)+)+)+$` test hung.
- The default lane no longer overflows its stack on a variable initialised from a read of
  itself (`var a = b[a]`) or a sealed method that calls itself in an `if` test; such inputs,
  seen in dead-code-injected obfuscator output, used to stop the worker and pass through
  unchanged.
- The default lane reads `cache[d(1)](key)` on a fresh `new Map()` by the method name `d(1)` decodes to, so a
  memoize cache whose method names were moved into the string array no longer refuses the unit.
- The default lane reads a control-flow storage object's members as the text they build, so the global-object
  getter `Function(s.Ncuch(s.IvYXD, d(1)))` and the forwarded `s.PwbRa(Function, text)` that control-flow
  flattening leaves are judged by their text instead of refusing a stateful unit.

## [0.2.1] - 2026-11-05

### Fixed

- `--unsafe` decodes a string array beside code that may hold the global object, such as
  core-js's global lookup or Babel's spread and construct helpers, as webcrack does. Such
  bundles were left fully encoded; the default lane still refuses them.

## [0.2.0] - 2026-11-04

### Added

- `--unsafe` now decodes everything webcrack 2.16 decodes on every free javascript-obfuscator
  option, checked by an option matrix of 1,100 generated samples in CI.
- Calls to pure lookup helpers with literal arguments fold to their value, so
  `console[dec(2)](dec(0), dec(1))` prints as `console.log("hello", "worold")`.
- A whole-program value-flow analysis lets the safe lane decode string arrays whose reads
  escape into code it can prove inert.
- Decoders that reset their memo cache (newer javascript-obfuscator releases) are decoded.
- Playground: refusal explanations, pass-by-pass stepping, a decoded-strings table and linked
  selection.

### Changed

- `--unsafe` assumes built-ins are pristine even when the program patches one, as webcrack does,
  and gets a larger step budget.

### Fixed

- Regex escapes such as `\b` no longer count as spelling a decoder name.
- Decodes deferred while wrappers were still being inlined are retried instead of silently
  skipped.
- Computed `Object.keys` keys and unused hoisted variables left behind by dead-code injection.
- The playground's Steps view works in Safari under the strict content security policy.

## [0.1.0] - 2026-11-01

First public release.

### Added

- Deobfuscation of javascript-obfuscator / obfuscator.io output: string arrays with their
  rotators, base64 and RC4 decoders and wrappers, control-flow proxy objects, `switch`
  flattening, self-defending and debug-protection code, and constant folding. Decoders run in a
  sandboxed, step-budgeted interpreter; the input is never executed.
- A safe lane (the default) that decodes only what it can prove from the program text, and an
  unsafe lane (`--unsafe`) that assumes built-ins are not patched and adds heuristic passes.
- Unminify and untranspile passes, including TypeScript, Babel, SWC and esbuild helpers.
- Unpacking of webpack 4/5, browserify, esbuild and Bun, SystemJS, AMD, UMD, Parcel, Metro,
  Turbopack and Closure bundles, with opt-in splitting of Rollup and Vite scope-hoisted bundles
  and unpacking of several input files together.
- Identifier renaming (`mangle`, `simple`, `unique`) and JSX reconstruction.
- The `untwist` command-line tool, the `untwist` library crate, and the `untwist`
  WebAssembly package used by the playground at https://untwist.dev.
