# Features

Untwist is a reimplementation of [webcrack](https://github.com/j4k0xb/webcrack) with two goals: speed,
and deobfuscating hostile input without running it. Untwist never executes the program it is
given. String decoders run inside a sandboxed, step-budgeted interpreter, and a decode is applied
only where Untwist can show from the program text that it gives the same result the original
would.

## What it does

- **Deobfuscate.** Finds javascript-obfuscator / obfuscator.io string arrays with their rotators,
  decoders (base64, RC4) and wrapper functions, and replaces each decoder call with the string it
  returns. It also removes the leftover machinery, inlines control-flow proxy objects, unflattens
  `switch` dispatch loops, strips self-defending and debug-protection code, and folds constant
  expressions.
- **Unminify.** Undoes minifier idioms: `!0` becomes `true`, comma sequences become statements,
  ternaries become `if`/`else`, Yoda conditions are flipped, `void 0` becomes `undefined`, and so on.
  A late tidy, run last, undoes uglify-js habits: a function-local variable or
  parameter reused for unrelated values gets one binding per value, an assignment evaluated first in
  a statement (`(c = c || {}).n++`) becomes its own statement, `typeof x == "s"` becomes `===`, and a
  read-only binding a `for` test reads moves out of the loop head. It runs after the library stage, and
  is skipped for bundles that are unpacked and for a program in which a library was recognised.
- **Untranspile.** Turns TypeScript, Babel, SWC and esbuild helpers for spread, destructuring,
  classes, generators and `async` back into native syntax. `Math.pow(a, b)` becomes `a ** b`
  when one operand is a plain number, string or boolean (so a BigInt operand throws in both forms),
  and with `--unsafe` Babel's array index loops and loose-mode `_createForOfIteratorHelperLoose`
  loops become `for...of` when the iterated value is a fresh array, a string or a new `Map`/`Set`
  whose iterator has no `return` for an early exit to call. Google Closure Compiler's `$jscomp`
  runtime (`SIMPLE` and `ADVANCED` output) is recognised by fingerprint: `$jscomp.global` becomes
  `globalThis` and polyfill registrations that install nothing on node go; with `--unsafe` its
  iterator loops become `for...of`, its classes `class`, its generator and async state machines
  `function*` and `async` functions, and the runtime nothing reads any more is removed.
- **Unpack.** Detects webpack 4/5 (including JSONP chunks), browserify, esbuild and Bun, rolldown
  (also Vite 8), SystemJS, AMD, UMD, Parcel, Metro, Turbopack and Closure bundles, extracts their modules and rewrites
  `require`/`import` specifiers to relative paths. Rollup and Vite scope-hoisted bundles can be
  split on request. Several input files can be unpacked together. The unpacked tree is untrusted
  code: its file names and contents come from the bundle. Do not open it with an editor or tool
  that runs project configuration on its own.
- **Rename.** Optional: `mangle` (short names, compatible with webcrack's `-m`), `simple` (short names per function),
  `unique` (readable, program-wide names such as `fn1`, `arr2`, `handler3`) or `smart` (names from evidence: `i`/`j`
  for loop counters, `item`/`index` and `acc` for array callbacks, `err` in `catch`, `fs` for `require("fs")`,
  `canvas` for `document.createElement("canvas")`, `ctx`, `data`, destructured keys and the property a function is
  exported or stored under; also the property a value is read from or written to, constructors (`socket` for
  `new WebSocket`, `vector3`, `floats`), element ids and storage keys (`chatList` for `getElementById("chatList")`),
  event handlers and their events (`onKeydown(keyEvent)`), timer and frame callbacks, `fetch` responses and bodies,
  setter values, export aliases, `is*` names for functions that return booleans, PascalCase for functions only used
  with `new`, and a parameter's name when every call passes the same named value; a name is reused in sibling scopes
  and numbered only where it would clash, and human-written names are left alone; long hex tokens such as
  `b475796ed633d5fd0485` count as machine-made here and are renamed when evidence names them).
- **CommonJS wrappers.** In every mode, the lazy `requireX()` wrappers that `@rollup/plugin-commonjs` writes
  (`if (hasRequiredX) return x; hasRequiredX = 1; ...`), terser's inlined forms of them, rolldown's
  `__commonJSMin` factories and the plugin's interop helpers (`commonjsGlobal`, `getDefaultExportFromCjs`,
  `getAugmentedNamespace`, `commonjsRequire`) get their names back when minification or obfuscation took them:
  `requireModule3`, `hasRequiredModule3`, `module3`, or the module's own name when one survives. Only names change;
  every wrapper still runs on its first call. Without `--rename` every function keeps its name, the wrapper functions
  and interop helpers included; only the flag, holder and parameter bindings are renamed (rename.md, "CommonJS
  wrapper names"). `--disable name-commonjs-wrappers` turns it off.
- **Libraries.** Recognises core-js 3 (`internals/*` and `modules/*`, every minor 3.0 to 3.51),
  regenerator-runtime, tslib, Babel helpers (`@babel/runtime` and inlined) and `@swc/helpers` by the exact shape
  of their functions, minified, mangled or obfuscated, and puts `// core-js 3.38–3.51: internals/global-this.js`
  above each matched module. With any `--rename` mode the matched bindings get the library's own names
  (`requireGetBuiltIn`, `getBuiltIn`, `isCallable`, ...); the report lists each library with its version range.
  `--disable library-names,library-rename` turns this off. The CLI binary carries the helper and core-js tables
  (cargo feature `libraries-corejs`, on by default); a binary built with `--no-default-features` gets core-js from a
  library collection instead (`untwist libraries update` or `--libraries DIR`).
- **JSX.** Rebuilds JSX from `React.createElement` and the automatic `jsx`/`jsxs` runtime.

## Playground

[untwist.dev](https://untwist.dev) runs Untwist in a Web Worker. Paste, drop or open a script and
press Run. You can browse and download the unpacked modules, compare input and output side by side,
read diagnostics and the run report, and edit the output with go to definition, find references
and rename. The output is byte for byte what the CLI gives for the same flags. The source is in
[`web/`](../web/README.md).

[main.untwist.dev](https://main.untwist.dev) runs the current `main` branch and is redeployed as
changes land. It has features that are mostly ready for the next release, so it can change
between visits; untwist.dev runs the latest release.

## Compared with webcrack

| | Untwist | webcrack |
| --- | --- | --- |
| Language | Rust (oxc) | TypeScript (Babel) |
| Runs the input's code | Never; decoders run in a sandboxed, budgeted interpreter | Runs decoders in `isolated-vm` |
| Decoding under tampering | Refuses what it cannot prove, by default | Assumes built-ins are unpatched |
| Bundlers | webpack, browserify, esbuild/Bun, rolldown/Vite 8, SystemJS, AMD, UMD, Parcel, Metro, Turbopack, Closure, Rollup/Vite (opt-in) | webpack, browserify |
| Untranspile helpers | TypeScript, Babel, SWC, esbuild, Closure Compiler (`$jscomp` runtime) | No |
| Rename modes | `mangle`, `simple`, `unique` | `mangle` |

Untwist's output is checked against webcrack's with differential harnesses (`cargo xtask
diff-unminify`, `diff-deobfuscate`, `diff-unpack`, `diff-mangle`, `diff-jsx`), which run Untwist in
an internal comparison mode limited to the passes webcrack has. Decoded output is also checked by
running both the input and the output under Node and comparing what they print. `cargo xtask
obf-options` runs javascript-obfuscator 5.9.1 output for every free option, pairs of the
high-impact ones and the four presets through both lanes and a pinned webcrack, and requires each
output to keep no obfuscator machinery and to print what the original program prints.
`--suggest-expect <file>` writes a whole replacement for its `EXPECT`. Each failure is named by its
cause, and each cause keeps the reason it already has in `EXPECT`.
`cargo xtask obf-options --dir fixtures/obfuscator-versions` runs the same checks on the version
matrix that `tools/obfuscated/versions.mjs` generates: twenty-one javascript-obfuscator releases from
0.10.2 to 5.11.0 (5.11.0 is covered on its own, so adding it left the older cells as they were), each with its own string array options (encoding, rotate, shuffle, index shift,
wrappers, calls transform, threshold) and one extra transform, placed at the top level, in an IIFE,
in a webpack 4 module or around a whole webpack 4 bundle, then left as is or minified with
uglify-js or terser. The cells cover every version × encoding × container × minifier and every
pair of the other choices. Its `EXPECT` says for each cell whether the run is refused with a named
reason or `MISSED` (no string array found, or calls left with no note).
`cargo xtask obf-fuzz --seed <n> --count <n>` draws random programs from a grammar of those
features, obfuscates them with random option sets and rewires the decoder (aliases, wrappers, inert
statements, strict mode, a wrapping function), then judges both lanes the same way. A failure is
grouped by the cause key of its first blocking note and shrunk to a small repro. Only causes listed in
`fixtures/fuzz/EXPECT` (open gaps) or `fixtures/obfuscator-io/SOUND_REFUSALS` (refusals that are the
right answer, on programs with the named feature) are allowed.
