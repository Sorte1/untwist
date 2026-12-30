# What Untwist guarantees

This page says what the two lanes promise, what they rest on, how the promise is checked against
node, and what every note Untwist can write means. The
[Safe and unsafe lanes](lanes.md) page and
[`known-divergences/`](known-divergences.md) hold the full wording of each premise; this page is
the summary and the index.

## The default lane

Without `--unsafe`, the output of every input behaves like the input: run under node 22 with the
same arguments, environment and files, it prints the same text on stdout and ends the same way:
the same exit code, an uncaught error included, or running on where the input keeps running. A rewrite is made only
when it can be shown from the program text that it keeps this. Where that cannot be shown, the
code is left as written and a note says why. Untwist never runs the program it is given: string
decoders and layer texts run in a sandboxed, step-budgeted interpreter that cannot reach the host.

The promise holds under these premises, which no rewrite checks:

1. **One input is a closed program.** Several classic scripts given in one run share one global
   scope, as scripts on one page do; a module is closed apart from its exports. A binding another
   input names is not inlined, removed or renamed.
2. **Code from outside the file** (`require` results, host functions, scripts not given to
   Untwist) writes no built-in and does not depend on the names the obfuscator picked for its
   string array and decoders. A removal that relies on this says so
   (`MACHINERY_REMOVED_UNDER_OUTSIDE_PREMISE`). Node's built-in modules are outside code too: a
   literal `require("node:X")` or `require("X")`, or a static `import`, of a module on a closed
   list (`path` and `url`) returns node's own exports, and a call of a listed export
   (`path.basename`, `path.join`, `url.fileURLToPath`, ...) returns a primitive or a fresh value,
   never the global object. The default lane uses this only while the module object sits in a
   never-written binding used for nothing but listed exports, and only for the real CommonJS
   `require` (or a webpack external left as one); a write to the module or an export, a module
   that escapes, a computed key, an unlisted member or a shadowed `require` keeps the program as
   written.
3. **No code gives `Object.prototype`** an accessor for a key the obfuscator generated, or a
   property named like a bundle's module id, chunk id or require request.
4. **No code replaces `Function.prototype.call`, `apply` or `bind`**, or reaches node's module
   objects or loader through `process` taken as a value.
5. **No value the program tests is `document.all`.**
6. **No code reads a function's caller** (`.caller`, `arguments.callee.caller`, a stack frame's
   `getFunction()`), and no code reads file names out of a stack trace.
7. **obfuscator.io's self-defending check would pass on the input**, and the host has
   `globalThis.TextDecoder` (for js-confuser's concealed strings).
8. **No code hands code text to a DOM API that evaluates it** (`document.write`, a `javascript:`
   URL, a script element's text, an event-handler attribute).
9. **No code reaches its own file another way** than the ones the own-file check sees (a path
   spelled out without a script extension, or held in a variable in an input that names no other
   form of its own path, the CommonJS wrapper's `arguments`).
10. **No debugger or inspector changes the program's values while it runs.** Every lane and every
    proof rests on this.
11. **A console disable or debug protection that matches obfuscator.io's template, up to the
    spelling of its constants (`1-1` for `0`, `'lo'+'g'` for `'log'`), was added by the
    obfuscator.** The default lane removes such a protection when no kept protection is registered
    with it (see below), so the output prints what the program printed before it was obfuscated:
    an input whose console disable silences the console part-way through prints more lines once it
    is gone. No note names this removal; the obfuscator gates check it by comparing the output with
    the source program, not with the obfuscated input.
12. **The host clock reads a year from 0 to 9999.** node's `Date()` text then holds the same
    separators and `GMT` at fixed positions in every time zone, and a JSFuck letter read from them
    decodes ([layers](known-divergences/layers.md)).
13. **No code reads the message of the error a property read of `null` or `undefined` throws.** A
    Closure Compiler object pattern rebuilt from member reads (`var {a, b} = s` from
    `var t = s, a = t.a, b = t.b`) throws the same `TypeError` at the same place, with
    destructuring's text (`Cannot destructure property 'a' of 's' as it is null.`) where the member
    read said `Cannot read properties of null (reading 'a')`
    ([untranspile](known-divergences/untranspile.md)).
14. **No code depends on how an engine message spells AfterPack's global-object parameter.** Both
    lanes write `globalThis` for the parameter AfterPack's wrapper binds to `globalThis`, so a
    failing call's message may read `globalThis.note is not a function` where the input's reads
    `Q.note is not a function`. Only the quoted name differs: the same error type is thrown at the
    same point, after the same effects ([deobfuscate](known-divergences/deobfuscate.md)).
15. **No code reads how an engine message spells a right-nested `||`, `&&` or `??`, a constant
    part of a computed member key, or a `for...of` source that starts with a comma sequence.**
    The printer writes `a || (b || c)` as `a || b || c`; both lanes merge `o["splic" + "e"]`
    (obfuscator.io's split strings) into `o.splice`, and the constant part of a key that stays
    computed, `o[z + ("a" + "b")]`, into `o[z + "ab"]`; and `sequence` moves the
    leading parts of `for (x of (a(), b))` in front of the loop, the way minifiers merge them in.
    A constant part of a key is also one that Untwist folds to a constant:
    `o[(function () { return 5 })()]` becomes `o[5]`, `o[-1/0]` becomes `o[-Infinity]`, and
    `--unsafe` writes `o[atob("YQ==")]` as `o.a`. A `for await` source follows the same rule as a
    `for...of` source.
    The value is the same, but a failing call, construction, destructuring or iteration of it
    quotes `(a || b || c)`, `o.splice` or `b` where the input's message quoted `(a || (b || c))`,
    `o[("splic" + "e")]` or `(a() , b)`; `o[z + ("a" + "b")]` is quoted as `o[(z + "ab")]` where
    the input's message quoted `o[(z + ("a" + "b"))]` ([unminify](known-divergences/unminify.md)).
16. **A string or array constant calls the built-in `String.prototype`, `Array.prototype` or
    `RegExp.prototype` method.** Both lanes fold `("a" + "b").split("|")` to `"ab".split("|")` and
    `[1 + 2].map(f)` to `[3].map(f)` even where a failed call would quote the receiver. A program
    that replaced `split` with something that is not a function would throw the same `TypeError`
    at the same point, but quoting `"ab".split` where the input quoted `("a" + "b").split`. One
    that replaced it with a function whose result is of another kind sees the same change when
    that result is called, iterated or has a missing method called: `"ab".split(...).map is not a
    function` where the input said `("a" + "b").split(...).map is not a function`. A pattern
    built with `new RegExp("...")` counts as a literal pattern only while the program never
    assigns the global `RegExp` ([unminify](known-divergences/unminify.md)).

No premise covers this known gap: when a call of a missing method fails, the error message may
name the string decoder, or show the string it returned, where the input's message names a wrapper or
alias of the decoder ([deobfuscate](known-divergences/deobfuscate.md)).

Inside those premises the default lane also keeps:

- every function's and class's `name` (unless `--rename` is given, which renames what it was
  asked to rename);
- a classic script's top-level binding names;
- every protection that may still run and that it cannot prove inert (self-defending blocks,
  domain locks, and a console disable or debug protection that does not match obfuscator.io's
  template), together with the protections it is registered with; a block registered with a kept
  protection is kept even when it matches the template (premise 11 covers only the removal of one
  that nothing kept depends on).

A whole input is passed through unchanged, with a warning, when it cannot be read safely at all:
node rejects it (`SYNTAX_ERROR_REFUSED`), oxc cannot parse it (`PARSE_UNSUPPORTED`,
`TYPESCRIPT_IN_JAVASCRIPT`), the binder does not model it (`ANNEX_B_UNMODELLED`), it may read its
own file (`OWN_FILE_READ`), it is too deep or too large for the budgets (`NESTED_TOO_DEEP`,
`PARENTHESES_TOO_DEEP`, `PRINT_TOO_LARGE`, `TOO_LARGE_FOR_THE_BUDGET`, `OVER_MEMORY_REFUSED`,
`OVER_TIME_REFUSED`), or its worker died (`WORKER_DIED`).

## The unsafe lane

`--unsafe` makes the default lane's promise under more premises, the ones webcrack makes.
[Safe and unsafe lanes](lanes.md) lists them in full; in short:

- built-in objects and prototypes are not patched, even when the program visibly patches one;
- a direct `eval` declares, reads and writes no local variable (the lexical passes still refuse a
  program whose `eval` may);
- no code observes a classic script's top-level bindings, or the obfuscator's string array,
  decoders, decoder aliases and protections, through the global object, reflection or global code
  text other than in the ways the scan sees, so they may be renamed or removed (a top-level `var`
  that is only ever assigned literal values is removed with its assignments);
- a string-array rotator reaches its checksum, an obfuscator.io domain lock passes, and no block
  function or direct `eval` overwrites a decoder alias, wrapper or decoder argument through
  Annex B hoisting;
- no other module calls an exported function of an obfuscated module before that module's own
  top-level code has finished (a circular import can). This covers only string-decoder
  machinery: the decoder, wrappers around it, aliases of either, an object that holds the decoder,
  the string array and its rotator, and ordinary code of the same shape
  (`function pick(i) { return words[i]; }`) ([deobfuscate](known-divergences/deobfuscate.md));
- no read of a function's caller or arguments reaches a bundled module's function, so sloppy
  bundles are split; inputs given beside a bundle are the files its relative imports load;
- apart from the check itself, no code reads, lists or sets the property a js-confuser
  `lock.integrity` check caches its hash under on the function it guards, and that includes the code
  the check guards in that same function (`Object.keys(arguments.callee)` beside its `return`), so the check is removed although the function is
  used other than called: with `function greet() { var h = greet.pyRM7J || (greet.pyRM7J = hash(…)); … }`,
  a later `console.log(Object.keys(greet).length)` prints `0` where the input prints `1`, and
  `greet["pyR" + "M7J"] = 5` before the first call no longer sets the check off;
- no code reads the RegExp legacy statics after a removed self-defending callback, or a decoded
  string decoder or its rotator, would have changed them;
- a top-level `var` of a whole-program eval layer may become a script binding
  (`LAYER_NEEDS_UNSAFE`);
- `--types` takes the first and the frame premises too: built-in results are typed and sloppy
  functions take their parameter types from their visible calls although the program names host
  globals or loads other code;
- no code reads the `name` of an anonymous function or class, so one may take the name of the
  binding or property it is assigned to, or lose the name of an AfterPack copy-chain parameter it
  passed through;
- a Closure Compiler class is only constructed, its constructor and methods are called with an
  object as `this`, and no code lists its keys or reads `superClass_` through an alias, so it
  becomes a `class` (in `ADVANCED` output too, where the renamed `inherits` and `construct` are
  recognised by their shape), and `Object.create` and `Object.setPrototypeOf` exist, so a kept
  class's `$jscomp.inherits` call becomes the statements it runs
  ([untranspile](known-divergences/untranspile.md));
- a tag function given a Closure Compiler template object does not list the object's keys or
  compare its `raw` array with the object, so every such call becomes a tagged template
  ([untranspile](known-divergences/untranspile.md));
- a value Closure Compiler destructures through `makeIterator` (or the copy of it `ADVANCED`
  output inlines, whose iterator method's `call` is then `Function.prototype.call`) is iterable,
  nothing observes
  whether its iterator is closed early or how often its `next` is called once it is done, and the
  result that ends it has no `value` (a generator destructured past its last `yield` returns
  nothing), so the run becomes an array pattern, and nothing observes whether an array pattern
  closes its iterator before or after its last element's properties are read, so a Closure
  Compiler object temporary that is that element nests into it
  ([untranspile](known-divergences/untranspile.md));
- the `apply` of a value Closure Compiler calls with spread arguments, own or inherited, is
  `Function.prototype.apply`, no object it spreads through `$jscomp.assign` has an own
  `__proto__` key, and an object it destructures with a rest element has no getter among the keys
  the pattern names, so spread calls get array spreads back and `$jscomp.assign` becomes object
  spread and rest
  ([untranspile](known-divergences/untranspile.md));
- a Closure Compiler generator object is not inspected, a value it delegates to with `yieldAll`
  is iterable, and an async function's code does not depend on how many microtask ticks an
  `await` takes, so `$jscomp.generator` state machines and
  `asyncExecutePromiseGeneratorProgram` programs become `function*` and `async` functions (in
  `ADVANCED` output too, where the renamed runtime is recognised by its shape), and
  the same holds for an async generator object (a value it delegates to with `yield*` gives
  results whose `done` is a boolean and holds no `return` or `throw` that is not a function),
  so `$jscomp.AsyncGeneratorWrapper` functions (and
  their renamed `ADVANCED` copies) become `async function*` and `makeAsyncIterator` loops
  `for await`
  ([untranspile](known-divergences/untranspile.md));
- every built-in an AfterPack string decoder reads when it runs is unpatched: the
  `String.fromCharCode`, `split`, `map`, `join` and `charCodeAt` its wrapper spells out, and any
  other its body reaches (`sort`, `reduce`, `concat`, `push`, `slice`, a `String` or `Array`
  method, `Math`), so their calls decode although the program may pass built-ins around as values;
- a classic script's top-level binding that AfterPack's callee proof reads (a binding assigned a
  function once, or a function declaration) is written through the global object only in the ways that proof's scan sees:
  not through a host property or call that returns the global object (`document.defaultView`,
  `frames[0].parent`, `opener`), nor through a host function that calls a strict function with
  the global object as `this` (a timer or event callback), nor through code text run as global
  code (`Function`, an indirect `eval`, a timer string);
- the global `globalThis` still names the global object, so AfterPack's opaque value and key fold
  to numbers, and `decode-afterpack-strings` writes `globalThis` for the wrapper's global-object
  parameter, although the program may reach the global object through a value the scan does not
  follow; a program that deletes `globalThis` or assigns it as a name or as a property of that
  parameter, of `this` or of `globalThis` (`globalThis.globalThis = ...`, or a computed key that
  is not a constant whose string value the scan knows) keeps the parameter; a strict function's
  `this` counts when the program calls a member of the global object (other than a built-in such
  as `parseInt`) or uses the global object as a value other than a `typeof` operand, not when
  only a host callback could hand it the global object;
- no code reads how an engine message spells AfterPack's opaque value test, opaque predicate pick or
  copy chain where a call, `new`, spread, `for...of` or destructuring fails: the unsafe lane folds
  the opaque test `k ^ C || x` that `fold-afterpack-opaque` settles to `x` (the test is `0`),
  settles an opaque predicate pick `((P) === 0 && [x] || [y])[0]` or `((P) !== 0 && [x] || [y])[0]`,
  where `P` is integer arithmetic over the opaque key alone such as `k * (k + 3) % 2 | 0`, to the
  element its test picks once the key's exact value is computed with the engine's own number
  arithmetic, and collapses a copy-chain call `((a, b) => (a = v, b = a))()` that
  `remove-afterpack-steps` reads to `v`, also where the value is a callee, a `new` target, a spread
  or `for...of` operand or a destructuring source, or the key of a member callee. When that value is
  not callable, not a constructor or not iterable, the output throws the same error type at the same
  point, after the same effects. A call, `new`, spread or object pattern differs only in the quoted
  text: `b[sk] is not a function` or `g is not a function or its return value is not iterable` where
  the input's message quoted `((k ^ C) || b)[((k ^ C) || sk)] is not a function`, `b[(((!((((k * (k
  + 3)) % 2) | 0) === 0)) && [(k ^ 276)]) || [sk])[0]] is not a function` or `(intermediate
  value)(intermediate value) is not a function or its return value is not iterable`. For `for...of`
  and an array pattern V8 describes the value of the input's test instead of quoting it, so the
  message reads `n is not iterable` where the input's read `object null is not iterable (cannot read
  property Symbol(Symbol.iterator))`. A predicate pick that is itself the callee keeps its array,
  which is the call's `this`, and may keep part of its text, and so does one that is the operand of
  `typeof` or `delete`, where the bare element would behave differently; a tagged template's tag, a
  `yield*` operand, a `for await...of` source, a test that settles to its own number instead of `x`,
  and a test whose `x` is a literal `null`, `undefined` or `void 0` keep the opaque text. A member
  `x` in a callee keeps its receiver-free form, so `(k ^ C || o.p)()` is quoted as `(0 || o.p) is
  not a function`. The default lane keeps the opaque text everywhere a message quotes it;
- no code reads the `length` of a function whose parameters js-confuser's variable masking turned
  into one rest array, so such a function gets named parameters back even when it is passed
  around as a value;
- no call the scan cannot see passes a value into a parameter that js-confuser's string concealing
  took for a getter or decoder, so the getter's calls decode even when its function is a method or
  is passed around as a value;
- the heuristic passes run: `template-literals`, `jsx` and `jsx-new`, and `fold-pure-calls` on a
  pure helper passed around as a value.

Under these premises the output still behaves like the input. Input written to break them (code
that patches the built-ins its decoder uses, or watches the global object for the machinery's
names) can come out behaving differently; that is the trade the flag makes.

## What neither lane promises

- Layout, comments and the order of independent declarations are not kept.
- Names: with `--rename` a function's `name` and anything derived from it may change.
- Timing, memory use, the text of `Function.prototype.toString` of a rewritten function, file
  names and line numbers in stack traces.
- The note texts, pass names and stage names in `--report`; only `schema_version` and the fields
  in [`report.schema.json`](report.schema.json) are stable ([`report.md`](report.md)).
- That something is decoded. A refusal is always allowed; it costs readability, not behaviour.
- That the unit files of `--view-split` run. They are slices of the output for reading; the
  output itself is the same with or without the flag, and it is what the promise covers.

## Options outside the promise

The promise is about the output of the default run and of `--unsafe`, `--rename` (apart from
names) and `--view-split`. These opt-in flags change what is written in ways the gates do not
check against the input:

- `--library-imports` hands modules to npm. The output behaves like the input only after
  `npm install` in the output directory, and only as far as the collection's complete rows are
  right: a row is complete only when webpack used the whole file, the package file names nothing a
  bundler substitutes (`process`, `global`, `__dirname`, `__filename`, `define`, `typeof module`,
  a `require` or `module` other than `require("...")` and `module.exports`), the package's
  `package.json` has no `browser` field other than a string naming its `main` file and no
  `browser` condition in its `exports` or `imports` map (either makes the bundler load other
  files than node does, so the generator writes no complete rows for such a package and records
  why under `complete_skipped`), node resolves the row's
  specifier to that file, and every lane gave the same shape. Shards written before this
  check are read with no complete rows, so nothing is replaced with them. A module is replaced
  only when it reads no wrapper `arguments`, requires only replaced modules of its own package and
  sits at `node_modules/PKG/FILE` (left to npm) or outside every `node_modules/` directory (a
  file that requires the package), and no directory above it but the output root holds
  `node_modules/PKG/`, since node would resolve the require there (a module under
  `sub/node_modules/` is kept with the reason `location`); nothing is replaced unless every module under `node_modules/` is, since npm
  install removes or overwrites the files it does not install. The report lists every kept module
  with its reason.
- `--restore svelte` and `--restore solid` write component files beside the output for reading
  and recompiling; the promise covers the JavaScript output, which the flag does not change.
- `--modern BASELINE` removes polyfills, so the output assumes an engine of that baseline with
  its own built-ins (the report says so); on an older engine it can behave differently.
- `--split-assume-modules` treats the split tree as ES modules, so `document.currentScript`,
  classic-script load timing and sloppy-mode top-level semantics are not kept
  ([known divergences](known-divergences/unpack.md)).

## How the promise is checked against node

Every gate below runs the input and Untwist's output under node 22 and compares what they print,
how they end and, for the obfuscator gates, that no machinery is left. The obfuscator gates
(`obf-fuzz`, `obf-options`, `sweep.mjs`) compare the output with the source
program before it was obfuscated, which is what premise 11 promises; the row tests compare it with
the input.

| Gate | What it checks | Where it runs |
| --- | --- | --- |
| Node row tests (`crates/*/tests/*_rows.rs`, `*_sabotage.rs` and ~210 other test files using `untwist_testing::node_rows`) | Hand-written premise and sabotage rows: each program and its output in both lanes print the same under node; sabotage rows patch a built-in or reach the machinery and must be refused | CI on every PR (`cargo nextest`) |
| `crates/untwist/tests/shared_global_rows.rs` | Two or three classic scripts run together as one page; both lanes, with and without renaming | CI on every PR |
| `crates/untwist/tests/fuzz_differential_rows.rs` | The WRONG findings of the fuzz differential campaigns (7.1), frozen as rows | CI on every PR |
| `cargo xtask obf-fuzz --seed 3 --count 100` | Random programs obfuscated with random option sets and rewired decoders, both lanes | CI lint job |
| `cargo xtask obf-options` (also `--dir fixtures/obfuscator-versions`, `--dir fixtures/js-confuser`, `--dir fixtures/javascript-obfuscator-lite`, `--dir fixtures/afterpack` and `--dir fixtures/afterpack-options`) | Every obfuscator.io 5.9.1 option alone, pairs and presets; twenty-one releases from 0.10.2 to 5.11.0; every js-confuser option; every javascript-obfuscator-lite 1.0.4 option alone and its defaults; the four AfterPack 1.2.2 presets, and its five presets with each Free setting changed one at a time, both lanes: prints what the original prints, no machinery left, failures only as listed in `EXPECT` | Before each PR, nightly |
| `tools/obfuscated/sweep.mjs` | A pairwise covering array over every javascript-obfuscator 5 option value, applied one to three times, both lanes; fails on a case not listed in `tools/obfuscated/EXPECT` | Release gate, nightly |
| `tools/bla-sweep` | 276 BLA (bla-agents 3.6.1) protected sources in bubblewrap, both lanes; any WRONG fails, no verdict or residue count may get worse than `EXPECT` | Release gate, nightly |
| `tools/svelte-restore/harness.mjs`, `tools/solid-restore/harness.mjs` | Restored components recompiled and rendered in jsdom beside the originals | Nightly |
| `tools/early-parity/run.sh` | Which syntax node 22 rejects, so `SYNTAX_ERROR_REFUSED` refuses exactly that | When the parser changes |
| Fuzz differential campaigns (`fuzz/`) | Pipeline fuzzing with every output run under node in both lanes; findings become rows above | Before a release |

The nightly workflow is [`.github/workflows/nightly.yml`](../.github/workflows/nightly.yml). It
uses only what is in the repository and public npm packages.

## Notes and refusals

Untwist reports what it did not do as notes. `--report text` prints each one as
`note: <pass>: <text>`, `--report json` lists them under `notes`, and a refusal that changes what
the user gets (an input passed through, a bundle not written, a decode the other lane would make)
is also printed as `warning: <text>` on stderr. The codes below are the names of the note
constants in the source; the text column of the source is the message. Each line says what the
note means and what you can do. Unless a line says otherwise, the code a note names is left as
written and still behaves as the input did: the note costs readability, not correctness, and there
is nothing to fix. Where `--unsafe` is named, the unsafe lane takes the premise that lets the
rewrite go ahead; use it only when you trust that the input does not tamper with the runtime.
A note that looks wrong for your input is worth an issue with the input attached.

`crates/untwist/tests/guarantees_doc.rs` fails when a catalogued note is missing here or a code
here is not in a catalogue.

### Pipeline

- `VM_INTERPRETER_KEPT`: a bytecode virtual machine was found and kept; untwist does not translate bytecode. Nothing to do.
- `REACH_REASON`: summary of why string-array calls were kept: code that may hold the global object or code text may reach the decoder. `--unsafe` assumes it does not.
- `UNSAFE_LANE_DECODES`: the default lane left a string array encoded because a built-in its decoder uses may be replaced. Rerun with `--unsafe` if the input does not patch built-ins.
- `BUDGET_MEMORY_REACHED`: the input reached `--max-memory`; the passes stopped and the output is the tree so far. Raise `--max-memory`.
- `BUDGET_TIME_REACHED`: the input reached `--timeout`; the passes stopped and the output is the tree so far. Raise `--timeout`.
- `BUDGET_UNPACK`: the run reached its budget during unpacking, so no bundle was written. Raise `--max-memory` or `--timeout`.
- `PANICKED`: an internal error part-way through a pass; this input's output may not run. Report it with the input.
- `UNPACK_PANICKED`: an internal error while unpacking; the inputs were written without a bundle. Report it.
- `UNPACK_TEXT_UNPARSABLE`: a final text did not parse again for unpacking; no bundle was written. Report it.
- `SLOT_NOT_RESERVED`: `--rename unique` could not reserve its counter block, so renaming was skipped for this input. Report it.
- `ANONYMOUS_SHELL_STRIPPED`: a `function anonymous(...)` shell around the whole program was removed. Nothing to do.
- `ANONYMOUS_SHELL_KEPT`: such a shell was found but kept, for the reason given. Nothing to do.
- `ANONYMOUS_SHELL_SCOPED`: the stripped shell's body declares names, so it stays inside a called function. Nothing to do.
- `GUARD_ON_ONE_LINE`: a surviving self-defending source check reads a function that was recognised and printed on one line, so that this check can still pass; the number says how many. It says nothing about a check or function untwist does not recognise: if the output hangs or stops early, run the input instead. Keep that line as it is when you edit the output.
- `GUARD_KEPT_ACROSS_LINES`: a surviving source check reads a function that cannot be printed on one line; the output may hang where the input runs. Keep the input for running and the output for reading.
- `SOURCE_READER_UNGUARDED`: a source check reads a function the output would print across lines; the input was passed through unchanged.
- `SOURCE_READER_UNGUARDED_MODULE`: the same in an unpacked module; the inputs were written without a bundle.
- `INTEGRITY_TEXT_CHANGED`: a kept integrity check (js-confuser's `lock.integrity`, or another that compares a hash of a function's text with a stored value) hashes a function whose text the output changes; the input was passed through unchanged.
- `NESTED_TOO_DEEP`: the input nests deeper than the parser's stack; passed through unchanged. Nothing to do.
- `PARENTHESES_TOO_DEEP`: parenthesised heads nest so deeply that parsing would take quadratic memory; passed through unchanged.
- `PRINT_TOO_LARGE`: the printed output would exceed the memory budget; passed through unchanged. Raise `--max-memory`.
- `UNPACK_TEXT_TOO_DEEP`: a final text nests too deeply to parse again for unpacking; no bundle was written.
- `TYPESCRIPT_IN_JAVASCRIPT`: TypeScript syntax in a JavaScript input; passed through unchanged. Strip the types first.
- `SYNTAX_ERROR_REFUSED`: node rejects the input with a SyntaxError; passed through unchanged. Fix the input or check `--source-type`.
- `PARSE_UNSUPPORTED`: node may run it but oxc cannot parse it (a call as an assignment target, `for (yield of ...)`); passed through unchanged.
- `ANNEX_B_UNMODELLED`: a function declared directly in an `if` beside a same-named lexical declaration; passed through unchanged.
- `OWN_FILE_READ`: the input may read its own file, so any rewrite changes what it reads; passed through unchanged in both lanes. Nothing to do.
- `WORKER_DIED`: the worker process ran out of stack or memory; passed through unchanged. Raise `--max-memory` or report it.
- `OVER_MEMORY_REFUSED`: the input went over `--max-memory` before its passes could stop; passed through unchanged. Raise `--max-memory`.
- `OVER_TIME_REFUSED`: the input ran past `--timeout` before its passes could stop; passed through unchanged. Raise `--timeout`.
- `TOO_LARGE_FOR_THE_BUDGET`: parsing alone would exceed `--max-memory`; passed through unchanged. Raise `--max-memory`.
- `ADMIT_PANICKED`: an internal error while reading the input before its parse; passed through unchanged. Report it.

### Layers (eval, Function and packer layers)

- `LAYER_PEELED`: a whole-program layer was replaced by the code it runs. Nothing to do.
- `LAYER_INLINED`: an eval layer was replaced by its code in place. Nothing to do.
- `LAYER_NOT_A_STRING`: the layer's argument is not a string, so there is no code to peel.
- `LAYER_BAILED`: computing the layer's text read the host, wrote outside the evaluator or used an unmodelled form.
- `LAYER_UNPARSABLE`: the layer's text does not parse as a script.
- `LAYER_INJECTION`: the `Function` parameters or body do not parse alone, so joining them could run code outside the function.
- `LAYER_TOO_DEEP`: the layer's text nests deeper than the stack the input was admitted with.
- `LAYER_TOO_LARGE`: the layer's text or its output is over the input's budget. Raise `--max-memory`.
- `LAYER_NEEDS_UNSAFE`: peeling would turn the layer's eval bindings into script bindings. Pass `--unsafe` to peel it.
- `LAYER_SHAPE`: the call or its site is not a shape the layer rules cover.
- `LAYER_SCOPE`: in place, the text would see bindings or declare names in another scope than `Function` or `eval` gives it.
- `LAYER_CAP`: the input already peeled the most layers one input may peel.
- `LAYER_CYCLE`: the layer's text equals an earlier layer of the same input.
- `LAYER_FUEL`: decoding the layer would spend more steps than the layer budget allows.

### Deobfuscate: string arrays and decoders

- `STRING_ARRAY_FOUND`: progress, a string array and its size. Nothing to do.
- `ROTATOR_FOUND`, `ROTATOR_NONE`: progress, whether the array has a rotator.
- `DECODERS_FOUND`: progress, how many decoders were found.
- `DECODED_CALL_SITES`: progress, how many decoder calls became strings.
- `NO_STRING_ARRAY_NOTE`: no string array, so the string-array passes did nothing.
- `SIMPLE_ARRAY_ACCESS`: a plain string array is accessed in a way other than a constant index.
- `ARRAY_READ_BEFORE_DECLARATION`: a read of the array may run before its declaration.
- `ARRAY_ALIAS_READ_BEFORE_DECLARATION`: a read of an array alias may run before its declaration.
- `ARRAY_ALIAS_NAME_NOT_UNIQUE`: the alias's name is declared more than once.
- `ARRAY_ALIAS_ESCAPES`: the alias is written or used as a value, not only indexed.
- `ARRAY_ALIAS_NAME_OBSERVED`: code may list the global object's names, where the alias is a property, so the alias was kept.
- `SIMPLE_ARRAY_UNDEFINED_NOT_GLOBAL`: an entry reads an `undefined` that a scope, `with` or direct eval may supply.
- `SIMPLE_ARRAY_READ_NOT_A_VALUE`: a read of the array is called, iterated or destructured.
- `SIMPLE_ARRAY_DIRECT_EVAL`: a direct eval can see the array's scope.
- `SIMPLE_ARRAY_WITH`: a `with` statement can see the array's scope.
- `SIMPLE_ARRAY_GLOBAL_REACH`: code that may hold the global object, or code text, may reach the array by name.
- `SIMPLE_ARRAY_NAME_OBSERVED`: code may list the global object's names, so the declaration was kept and only its reads inlined.
- `LEGACY_ARRAY_REACHED`: an old-style string array may be reached by name through the global object, `with` or direct eval. `--unsafe` assumes no code observes the machinery that way.
- `LEGACY_ARRAY_SHARED_GLOBAL`: another input of the run may reach the old-style array. Give the input on its own if the files do not share a page.
- `LEGACY_DECODER_BEFORE_ARRAY`: code that may call the decoder, such as an imported file, runs before the array is declared.
- `LEGACY_ROTATOR_AFTER_CODE`: code that runs before the rotator may replace the array methods it uses.
- `STRING_ARRAY_ESCAPES`: the array is reachable from code other than its decoders and rotator, which may change it.
- `STRING_ARRAY_DECLARED_UNDEFINED`: an entry reads an `undefined` that a scope, `with` or direct eval may supply.
- `STRING_ARRAY_GLOBAL_REACH`: code that may hold the global object, or code text, may reach the array's function by name. `--unsafe` assumes it does not.
- `ROTATOR_NOT_TOP_LEVEL`: the rotator is not a top-level statement, so when it runs is not proven.
- `CODE_BEFORE_ROTATOR`: code that may run precedes the rotator, so a call may see the array unrotated.
- `ROTATOR_NOT_SEALED`: the rotator touches bindings other than its own, the array and the decoders.
- `DECODER_REGEXP_STATICS`: the decoders or the rotator may run a regular expression and code may read `RegExp.$1` or another static it sets, so the unit was kept. `--unsafe` assumes no code reads them.
- `ROTATOR_HOLDS_PROTECTION`: the rotator holds a protection block that may still run, so the default lane keeps it and its array. `--unsafe` removes protections.
- `MACHINERY_INCOMPLETE`: the stamped machinery is incomplete, so nothing was decoded.
- `MACHINERY_NOT_INITIALISED`: the array or a decoder may be unset when the rotator runs.
- `MACHINERY_IN_A_BLOCK`: a decoder is declared in a block and its name is used outside it (Annex B).
- `MACHINERY_NAME_SPELLED`: a string in the program spells the decoder's name, so code built at run time may reach it.
- `MACHINERY_NAME_BOUND`: the input already uses the name spelling reserved for marked machinery; nothing was decoded. Report it.
- `MACHINERY_REDECLARED`: the decoder's name is declared again, so a call may reach another function.
- `MACHINERY_READ_BEFORE_DECLARATION`: the array or a decoder is a `var`/`let`/`const` function expression that may be called before it is set.
- `MACHINERY_CONSTANT_WRITTEN`: the array or a decoder is a `const` that code assigns to (which throws).
- `MACHINERY_SHARED_GLOBAL`: another input of the run may reach the array or a decoder through the shared global scope. Give the input on its own if the files do not share a page.
- `MACHINERY_NAME_OBSERVED`: code may list the global object's names, so the machinery was kept and only its calls inlined. `--unsafe` assumes no code observes it.
- `MACHINERY_REMOVED_UNDER_OUTSIDE_PREMISE`: the machinery was removed under premise 2 above (outside code does not depend on its names). Nothing to do.
- `MACHINERY_REFERENCES_KEPT`: some references to the array or its decoders did not decode, so the machinery stays.
- `MACHINERY_NOT_A_LIST_MEMBER`: a machinery statement is not in a statement list, so it could not be removed.
- `ROTATION_NOT_QUIET`: no call uses the string array any more, but its rotator still runs its decoders, and it is not proven that the rotator ends and has no other effect (a decoder that logs, counts or writes, a checksum it never reaches, a built-in the program replaced before it), so both stay. A second note gives the reason. Under `--unsafe`, which assumes that the rotator ends and that the built-ins are untouched, they stay when a decoder has an effect, when the rotator runs too long to be followed and the text of its decoders does not rule one out, and when `ROTATION_STEPS_SPENT` is given.
- `ROTATION_STEPS_SPENT`: checking the rotators no call needs has used this input's shared number of steps (512 million; the steps of a rotator that never ends count sixteen times, so about four small ones use it up), so the units not checked yet stay, in both lanes.
- `MACHINERY_NAME_UNREADABLE`: the decoder's original name cannot be read back from the source, so the unit was not decoded.
- `DECODED_NAME`: a decoded string spells the name of the array or a decoder, so the unit was left undecoded.
- `DECODER_USED_AS_VALUE`: a decoder is used other than as a callee, so it may run from an uncollected site.
- `DECODER_WRITTEN_OUTSIDE`: the decoder's binding is assigned outside its body.
- `DECODER_NOT_READ_ONLY`: a decoder does more than read the array.
- `DECODER_READS_OUTER_BINDING`: a decoder reads an outer binding that is not a standard global.
- `GUARDED_ESCAPE_LIVE`: a decoder is reached outside its calls in a branch the decoded strings do not prove dead.
- `UNATTRIBUTED_DECODER`: a decoder does not reference exactly one stamped array.
- `WITH_STATEMENT`: the program has a `with` statement, so no unit was decoded.
- `DIRECT_EVAL_SCOPE`: a direct eval can see the array's scope.
- `BLOCK_FUNCTION_NAME`: a block function shares the binding's name and sloppy code also binds it in the enclosing function (Annex B).
- `BUILTIN_PATCHED`: the program replaces a built-in the decoder or rotator uses. `--unsafe` assumes built-ins are not patched.
- `BUILTIN_ALIAS_PATCHED`: the program may replace such a built-in through a value that can hold it. `--unsafe` assumes it does not.
- `WEBPACK_BOOTSTRAP_UNPROVEN`: the webpack bootstrap's module table was not proven private, so its calls count as unknown code.
- `UNSTAMP_BLOCKED`: a refused unit's original names could not be restored, because another declaration now holds them.
- `UNSTAMP_FREE_REFERENCE`: a refused unit's original name is also used undeclared elsewhere, so it was not restored.
- `UNSTAMP_DISABLED`: `unstamp-remaining-machinery` is disabled, so the program is kept as it was before deobfuscation. Enable that pass.
- `SCOPE_HAZARD`: a `with` statement or direct eval may reach the decoder by a name this stage renames; the stage ran anyway and each rewrite checks the hazard itself. Nothing to do.

### Deobfuscate: decoding

- `DECODE_BAILED`: the sandbox stopped decoding a call (unmodelled form or host access).
- `DECODE_BUDGET_SPENT`: the input's decoder heap budget is spent; the remaining sites stay encoded. Raise `--max-memory`.
- `DECODE_FUEL_SPENT`: the input's decoder step budget is spent; the remaining units stay encoded.
- `POINTS_TO_GAVE_UP`: the points-to analysis ran out of its step budget, so only the built-in alias scan judged writes that may reach a built-in the decoders use; host values that may hold the global object were not checked.
- `DECODE_ERROR`: a call site did not decode to a string.
- `NON_STRING_RESULTS`: some call sites decoded to something other than a string.
- `NON_PRIMITIVE_RESULT`: a call site decoded to an object, which has no literal form.
- `TERNARY_HOLDS_A_SCOPE`: the decoder's ternary argument holds a function or class the split copy cannot carry.
- `NO_LITERAL_INITIALISER`: an external constant used as a decoder argument has no literal value.
- `NO_PRECEDING_ASSIGNMENT`: no literal assignment precedes that external reference.
- `WRITTEN_BESIDE_THE_READ`: the external variable is written in the statement that reads it.
- `GLOBAL_BINDING_REACHED`: code that may hold the global object may write that top-level binding, so its value was not inlined.
- `ASSIGNMENT_NOT_BESIDE_THE_DECLARATION`: the external variable's declaration and assignment are in different statement lists.
- `USE_BEFORE_INITIALISATION`: the external constant may be read before its initialiser runs.
- `NON_LITERAL_WRITE`: the external variable is also written with a non-literal value, or by a write that may be skipped or repeated.
- `REFERENCE_NOT_DOMINATED`: the external reference is not later in the assignment's statement list.
- `INIT_ORDER_BUDGET`: the init-order analysis ran out of budget, so candidates that need it were refused.

### Deobfuscate: decoder wrappers and aliases

- `WRAPPER_ALIAS_NOT_REMOVABLE`: the alias is not declared exactly once in a plain declaration.
- `WRAPPER_ALIAS_NOT_CONSTANT`: the alias is written again after its declaration.
- `WRAPPER_ALIAS_ALREADY_INITIALISED`: the alias declaration has an initialiser, so the assignment was kept.
- `WRAPPER_ALIAS_EXTRA_WRITES`: the alias is written outside its aliasing assignment.
- `WRAPPER_ALIAS_READ_BEFORE_THE_ALIAS`: the alias may be read before it is set.
- `WRAPPER_ALIAS_SELF_ASSIGNMENT`: a decoder self-assignment was kept.
- `WRAPPER_ALIAS_LAZY_DECODER`: the decoder replaces itself on its first call and the alias is used other than as a callee.
- `WRAPPER_ALIAS_GLOBAL_REACH`: code that may hold the global object may reach the top-level alias by name. `--unsafe` assumes no code observes decoder aliases.
- `WRAPPER_OBJECT_ALIAS_THIS`: an object holds the decoder and a decoder reads `this`.
- `WRAPPER_OBJECT_ALIAS_OTHER_USE`: the object holding the decoder is used for more than that one property.
- `WRAPPER_SITE_KEPT`: one wrapper call site was left alone.
- `WRAPPER_DEFERRED`: a wrapper call waits for the next round. Nothing to do.
- `WRAPPER_NESTED_FUNCTION`: the wrapper returns a call holding a function or class whose bindings substitution would capture.
- `WRAPPER_SITE_SCOPED_ARGUMENT`: an argument holds a function or class the substituted copy cannot carry.
- `WRAPPER_SITE_UNDECLARED_ARGUMENT`: an argument reads an undeclared name, whose ReferenceError substitution may drop.
- `WRAPPER_SITE_OBJECT_TEST`: an argument uses `in` or `instanceof`, which can throw or run code.
- `WRAPPER_SITE_IGNORED_WRITE`: an argument assigns to a name that may not take the value, such as `NaN` or a function expression's own name.
- `WRAPPER_SITE_IMPURE_ARGUMENT`: an argument has side effects that substitution would repeat, drop or reorder.
- `WRAPPER_BODY_NOT_SELF_CONTAINED`: the wrapper reads more than its parameters and the machinery.
- `WRAPPER_BINDING_UNSTABLE`: the wrapper's binding is written again or reachable from outside its block.
- `WRAPPER_GLOBAL_REACH`: code that may hold the global object may reach the top-level wrapper by name.
- `WRAPPER_SIGNATURE_NOT_PLAIN`: the wrapper is async, a generator or has non-simple parameters.
- `WRAPPER_READ_BEFORE_DECLARATION`: the wrapper is a `var` function expression that may be read while still undefined.
- `WRAPPER_PARTIAL`: some of a wrapper's sites were substituted, so the wrapper stays.

### Deobfuscate: objects and control flow

- `OBJECT_MISSING_PROP`: an object was not inlined because a property read is not defined on it.
- `OBJECT_AMBIGUOUS_KEY`: the object literal has a `__proto__` key, or defines a key more than once and not every
  value is a plain string or number (then the last value is the one a read sees).
- `OBJECT_READ_BEFORE_DECLARATION`: a read of the object may run before its declaration.
- `CONTROL_FLOW_MISSING_PROP`: a control-flow object read names a missing property.
- `CONTROL_FLOW_DUPLICATE_KEY`: the control-flow object defines a key twice.
- `CONTROL_FLOW_NON_CONSTANT_KEY`: a computed key is not a constant string.
- `CONTROL_FLOW_UNCALLED_FUNCTION_PROPERTY`: a function property is read without a call, so its identity must stay shared.
- `CONTROL_FLOW_USE_BEFORE_INIT`: a read of the object may run before its declaration.
- `CONTROL_FLOW_OBJECT_PARTIAL`: some reads were inlined and the object stays for the rest.
- `CONTROL_FLOW_NEST_TOO_DEEP`: calls nest more than 256 deep; inlining would copy arguments per level.
- `CONTROL_FLOW_LIVE_MUTATION`: the object is written or escapes outside a dead branch.
- `CONTROL_FLOW_DEAD_WRITE_KEPT`: a write in a dead branch stays inside a statement that is not wholly dead; it never runs.
- `CONTROL_FLOW_DIRECT_EVAL`: a direct eval can see the object's scope.
- `CONTROL_FLOW_WITH`: a `with` statement inside the object's scope.
- `CONTROL_FLOW_GLOBAL_REACH`: the object is a script global that code holding the global object may reach.
- `CONTROL_FLOW_RENAMED_BEFORE_INSERTION`: the inlined copy waits for the next round. Nothing to do.
- `LOGICAL_FORWARDER_ARGUMENT`: the property forwards to `&&`/`||` and an argument may throw, which inlining could skip.
- `SWITCH_SEQUENCE`: the dispatch order does not match the case labels.
- `SWITCH_FALLTHROUGH`: a case falls through into another case or out of the switch.
- `SWITCH_CASE_EXIT`: a case leaves the dispatch loop with `break` or a labelled `continue`.
- `SWITCH_CASE_SHADOW`: a case declares a binding that would collide once lifted.
- `SWITCH_CASE_BINDING_SHARED`: a case's binding is referred to from outside the case.
- `SWITCH_BINDING_BLOCK_FUNCTION`: a block function shares the name of the counter or order array (Annex B).
- `SWITCH_BINDING_DIRECT_EVAL`: a direct eval can reach the counter, the order array or a case declaration.
- `SWITCH_BINDING_GLOBAL_REACH`: the counter or order array is a script global that code holding the global object may write.
- `MERGE_USE_BEFORE_INIT`: the object's only read may run before its declaration.
- `MERGE_ADOPTED_DYNAMIC_KEY`: comparison mode merged a computed key; differs from the input only for `__proto__` keys (comparison mode only).

### Deobfuscate: other rewrites

- `DEAD_CODE_DISCARDED_FUNCTION`: the never-taken branch declares a sloppy-mode function that also binds in the enclosing function.
- `GLOBAL_NOT_EVALUATED`: a built-in call was not folded because the result could not be proven.
- `GLOBAL_REBOUND`: the program assigns or declares the built-in's name.
- `GLOBAL_PATCHED`: the program may replace the built-in through the global object or keeps a reference to it. `--unsafe` assumes built-ins are not patched.
- `VAR_FUNCTION_READS_ARGUMENTS`: the function reads `arguments`, which aliases its parameters.
- `VAR_ARGUMENTS_PROPERTY_ALIAS`: the program reads an `arguments` or `caller` property somewhere, so no parameter assignment became a `var`.
- `VAR_PARAMETER_WRITTEN_AGAIN`: the parameter is written elsewhere.
- `VAR_PARAMETER_USED_BEFORE_THE_ASSIGNMENT`: the parameter is read before the assignment runs.
- `DEAD_ASSIGNMENT_READ_BEFORE_THE_WRITE`: the hoisted `var` is read before the assignment, so the declaration stays empty.

### Deobfuscate: protections

- `SELF_DEFENDING_REFERENCE_KEPT`: a call controller is still referenced elsewhere, so the self-defending block stays. `--unsafe` removes protections.
- `SELF_DEFENDING_BUILTIN_PATCHED`: the program may replace a built-in the self-defending callback calls, so the block stays. `--unsafe` assumes built-ins are not patched.
- `SELF_DEFENDING_GLOBAL_REACH`: the call controller is a top-level script name that code holding the global object may reach. `--unsafe` assumes no code observes protections.
- `DEBUG_PROTECTION_REFERENCE_KEPT`: the debug protection function is still referenced elsewhere.
- `DEBUG_PROTECTION_KEPT_STILL_RUNNING`: kept code next to a timer or call controller can still start the debug protection. `--unsafe` removes protections.
- `DEBUG_PROTECTION_KEPT_WITH_CONTROLLER`: another kept protection may run, so this one was kept with it so the program keeps running as before.
- `DEBUG_PROTECTION_GLOBAL_REACH`: the debug protection is a top-level script name that code holding the global object may reach. `--unsafe` assumes no code observes protections.
- `PROTECTION_HOIST_BLOCKER_KEPT`: the protection's name stops a block function from binding in the enclosing function, so it stays.
- `PROTECTIONS_KEPT_TOGETHER`: one registered protection may still run, so every block registered the same way and every debug timer was kept with it. `--unsafe` removes them.
- `DOMAIN_LOCK_KEPT`: a domain lock reads the host's `document` and `location`, so the lock and what it can see were kept. `--unsafe` assumes the lock passes and removes it.

### Deobfuscate: internal guards

These guard a step that the earlier checks should have made impossible. Seeing one in a report is
a bug: the code it names is kept as written, and an issue with the input is welcome.

- `ARRAY_ELEMENT_NOT_FOUND`: a substituted array index has no element.
- `ARRAY_READS_NOT_ALL_SUBSTITUTED`: the array declaration stayed because not every read was substituted.
- `ALIAS_REMOVAL_PLAN_INCOMPLETE`: only some planned alias removals applied.
- `OBJECT_PROP_VALUE_MISSING`: a property's value was not found when inlining.
- `OBJECT_PROPS_PARTIAL`: an object literal stayed because some reads were not inlined.
- `OBJECT_PROPS_SPANS_EXHAUSTED`: the synthetic span counter ran out.
- `WRAPPER_ALIAS_NOT_AN_IDENTIFIER`: an alias assignment's right-hand side is not a name.
- `WRAPPER_ALIAS_NO_SPAN`: an alias assignment has no usable span.
- `WRAPPER_BODY_MISSING`: a wrapper body was not at its recorded span.
- `WRAPPER_ROUNDS`: decoder wrappers did not settle within the round limit.
- `DECODE_PARTIAL`: a decoder returned for only some of its sites.
- `MACHINERY_NO_USABLE_SPAN`: a machinery statement has no usable span.
- `MACHINERY_PARTIAL_REMOVAL`: only some machinery statements were removed.
- `CONTROL_FLOW_SPANS_EXHAUSTED`: the synthetic span counter ran out while folding keys.
- `CONTROL_FLOW_SHAPE_LOST`: a control-flow object was not where it was recorded.
- `DEAD_CODE_UNMERGEABLE`: the taken branch declares a binding that cannot be merged.
- `MERGE_SPANS_EXHAUSTED`: the synthetic span counter ran out while merging an object.
- `VAR_DECLARATION_NOT_REBUILT`: an assignment could not be rebuilt as a `var` declaration.
- `SELF_DEFENDING_NO_USABLE_SPAN`: a matched self-defending statement has no usable span.
- `DEBUG_PROTECTION_NO_USABLE_SPAN`: a matched debug-protection statement has no usable span.
- `DEOBFUSCATE_SPANS_EXHAUSTED`: the process used every synthetic span. Run fewer or smaller inputs per process.
- `ROUND_CAP`: the deobfuscate rounds hit their cap.
- `DECODE_DEFERRED_AT_STOP`: decoding was still deferred when the rounds stopped.
- `PREPARATION_STOPPED_EARLY`: the preparation step stopped before it finished.
- `INIT_ORDER_OVERFLOW`: the program has more statements or references than a 32-bit index holds. Split the input.
- `EDIT_PLAN_INCOMPLETE`: only some planned edits applied.
- `PROTECTION_REMOVAL_PLAN_INCOMPLETE`: only some planned protection removals applied.

### JSX

- `ATTRIBUTE_SHAPE`: a prop is a getter, setter, method or a key no attribute can spell; the element stays a call.
- `ELEMENT_NAME_SHAPE`: the element type has no tag spelling.
- `COMPONENT_LOOKING_STRING`: a string type JSX would read as a component reference.
- `LOWERCASE_UNBOUND`: a lowercase type that is no binding, so it cannot be renamed away from the HTML tag.
- `TYPE_HOISTED`: the type was hoisted into a `const` before the statement so it can be a tag. Nothing to do.
- `HOIST_ANCHOR_UNRESOLVED`: the type reads a binding not visible where the `const` would go.
- `HOIST_ORDER`: hoisting the type would change what runs first.
- `KEY_SHAPE`: development-runtime arguments or a key given twice, which one `key` attribute cannot express.
- `CHILDREN_SHAPE`: the `children` prop is not last, repeated or holds holes or spreads.
- `COMPONENT_NAME_EXHAUSTED`: every `Component` name up to the suffix budget is taken.
- `HOISTS_NOT_PLACED`: internal guard: a hoisted type's anchor statement disappeared. Report it.

### Unminify and untranspile

- `LET_TO_CONST_SCOPE_HAZARD`: direct eval or `with` may write a binding, so `let` stays `let`.
- `UNWRAP_COMMA_CALL_SCOPE_HAZARD`: direct eval or `with` may supply a receiver, so `(0, f)()` stays.
- `UNTRANSPILE_SCOPE_HAZARD`: direct eval or `with` may rebind a helper, so the helpers stay.
- `UNTRANSPILE_BUILTINS_WRITTEN`: the program writes a built-in the helpers rely on, so the helpers stay.
- `UNTRANSPILE_UNKNOWN_HELPER`: a helper's body matches no known version.
- `UNTRANSPILE_OBJECT_REST_KEPT`: the object rest helper copies through `[[Set]]`, which rest syntax does not.
- `UNTRANSPILE_CLASS_PROTOTYPE_OPEN`: the class helper leaves `prototype` writable, which a class does not.
- `UNTRANSPILE_MACHINE_KEPT`: a generator state machine does not map onto structured statements.
- `UNTRANSPILE_ASYNC_KEPT`: a transpiled async function would change meaning as an `async` function.
- `UNTRANSPILE_HELPER_UNTRUSTED`: the helper binding may hold something else when a call runs.
- `UNTRANSPILE_CLOSURE_KEPT`: a Closure Compiler polyfill registration was kept: the built-in scan could not show that nothing the program ran before it wrote a built-in, or a kept registration may replace one node has.
- `UNTRANSPILE_CLOSURE_SHARED`: a Closure Compiler runtime and its polyfills were kept because another input of the same run may write a built-in they rely on, or uses one of the runtime's names. The note says which input comes first. If the files do not depend on each other, run them one at a time to have the runtime removed.
- `UNTRANSPILE_CLOSURE_CLASS_KEPT`: a Closure Compiler class stays a constructor function: it is called without `new`, its `prototype` is written or listed, it is used before its definition, or its code may behave differently as strict code.
- `UNTRANSPILE_CLOSURE_GENERATOR_KEPT`: a Closure Compiler generator or async state machine stays a state machine: its program reads `this`, `arguments` or its context other than through the runtime's calls, jumps past a `finally` block, enters a `finally` block at a depth its place does not have, or an address does not keep the handlers a restored `try` would give it.
- `UNTRANSPILE_CLOSURE_LOOP_KEPT`: a Closure Compiler per-iteration loop object stays an object: it is read or written other than through its properties and the closures it is handed to, or a binding it would become could not be declared in the loop.

### Unpack

- `UNSAFE_PATH_REPLACED`: a module path that could escape the output folder was replaced. Nothing to do.
- `UNSAFE_OUTPUT_PATH_REPLACED`: an output path that could escape the folder was replaced.
- `PATH_COLLISION`: two modules map to one path; the note names the other path this one was written to.
- `MAPPING_UNSAFE_PATH`: a source-map path that could escape the folder was ignored.
- `MAPPING_UNMATCHED`: a source-map entry matches no module.
- `MERGE_KIND_MISMATCH`: a chunk of another bundler kind was ignored when merging.
- `LATER_ENTRY_IGNORED`: a later chunk's entry was ignored; the first one is kept.
- `SECOND_SELF_CONTAINED`: a second self-contained bundle was not merged.
- `ENTRY_CANDIDATES`: several top-level require calls and no entry marker; the first is used.
- `REQUIRE_MISSING`: a require names a module not in the bundle. Give the missing chunk as another input.
- `RENAMED_FUNCTION_NAME`: unpacking would rename a binding that names a function while the bundle may read names; not unpacked.
- `MISBOUND_RENAME`: a factory parameter would be renamed to a name whose binding cannot be proven; not unpacked.
- `UNHANDLED_HELPER`: an unknown webpack `require.*` helper.
- `FACTORY_NOT_CLOSED`: a module factory reads outside its own scope; no bundle is written.
- `EVAL_NAME_REBOUND`: code text would reach a binding of the unpacked file; no bundle is written.
- `SLOPPY_FRAME`: a function could read its caller, which differs once split; no bundle is written. `--unsafe` assumes no such read and splits it.
- `RUNTIME_HELPER_NOT_CLOSED`: a runtime helper cannot move to a runtime module.
- `SHAPE_REFUSED`: a bundle shape was found but not proven; no bundle is written.
- `GROUP_REFUSED`: linked inputs were refused as a whole; no bundle is written for them.
- `RUNTIME_NOT_PROVEN`: the code is not proven to be webpack's runtime; no bundle is written.
- `REQUIRE_NOT_SHARED`: the require function is used in a way split files cannot share; no bundle is written.
- `RUNTIMES_DIFFER`: two webpack runtimes differ; no bundle is written.
- `CHUNK_START_UNPROVEN`: a chunk runs code on arrival that is not webpack's deferred-entry list; no bundle is written.
- `DEFERRED_WITH_RUNTIME`: modules start once the runtime loads, which split files cannot order; no bundle is written.
- `DEFERRED_NOT_RUN`: these modules start only after the runtime loads other files. Give those files too.
- `DUPLICATE_DIFFERS`: two inputs define a module differently and the load order is unknown; no bundle is written.
- `HOST_ROUTE`: node would load a different file than the bundle does; no bundle is written.

### Notes outside the catalogues

A few passes write notes that are composed at run time and have no code: renaming (`... may defeat
scope analysis; the N bindings it can see keep their names`, and the smart, library and modern
renamers' `so ... was left unrenamed` / `so no core-js module was removed`), the Svelte and Solid
restore (`svelte: Name kept as JS: reason`, `solid: Name kept as JS: reason`), the types stage
(its refusal reasons are counted under `types` in the JSON report) and the WebAssembly extraction
(`wasm` notes, [known-divergences/wasm.md](known-divergences/wasm.md)). Each one keeps the code it
names as written.
