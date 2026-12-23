<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/logo-dark.svg">
    <img src="docs/assets/logo.svg" alt="Untwist" width="270">
  </picture>
</p>

Untwist is a JavaScript deobfuscator, unminifier and unbundler written in Rust on the
[oxc](https://oxc.rs) toolchain. It reads obfuscated, minified or bundled JavaScript and gives back
readable source: string arrays decoded, control flow unflattened, minifier idioms undone,
transpiler helpers turned back into native syntax, bundles split into modules and, on request,
identifiers renamed.

It is a reimplementation of [webcrack](https://github.com/j4k0xb/webcrack) with two goals: speed,
and deobfuscating hostile input without running it. Untwist never executes the program it is
given. String decoders run inside a sandboxed, step-budgeted interpreter, and a decode is applied
only where Untwist can show from the program text that it gives the same result the original
would.

Try it in the browser at **[untwist.dev](https://untwist.dev)**. The playground runs the same
engine as WebAssembly, and your code never leaves the page.

[main.untwist.dev](https://main.untwist.dev) runs the current `main` branch and is redeployed as
changes land. It has features that are mostly ready for the next release, so it can change
between visits; untwist.dev runs the latest release.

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

## Install

### CLI

```sh
cargo install untwist-cli
```

This installs the `untwist` binary. It needs Rust 1.98 or newer.

### Rust library

```sh
cargo add untwist
```

```rust
use untwist::{Options, Pipeline};

let output = Pipeline::new(Options::default()).run("var a = !0;");
println!("{}", output.code());
output.write_to("out-dir")?;
```

### npm (WebAssembly)

```sh
npm install untwist
```

```js
import init, { run } from 'untwist';

await init();
const result = run(source, '--unsafe', false);
console.log(result.stdout);
```

The package is the single-threaded WebAssembly build the playground uses; see its
[README](crates/untwist-wasm/npm/README.md) for the full API and the flag format.

### MCP server for AI agents

```sh
claude mcp add untwist -- untwist mcp        # or: -- npx -y untwist-mcp@latest
```

`untwist mcp` gives an agent tools to fetch a page's scripts, unpack, deobfuscate, restore and
page through the results, confined to one workspace directory. It checks for new releases and
updates itself unless told not to. [docs/mcp.md](docs/mcp.md) has the setup for Claude Code,
Claude Desktop and Cursor, the tool list, the auto-update behaviour and every network use.

## Usage

```
untwist input.js                 # print the result to stdout
untwist input.js -o out-dir      # write deobfuscated.js (and modules, if a bundle is found)
untwist a.js b.js -o out-dir     # unpack several files together
cat input.js | untwist           # read from stdin
```

Common flags:

| Flag | What it does |
| --- | --- |
| `-o, --output DIR` | Write `deobfuscated.js`, and, when a bundle is found, `bundle.json` and one file per module. A `.cjs` or `.mjs` input keeps its extension (`deobfuscated.cjs`, `deobfuscated.mjs`), so node reads the file under the input's goal. With several inputs each is written as `deobfuscated.<name>.js`; when only some of them form the bundle (a chunk unpacked without its loader, or an entry whose chunks are not bundles), every input is written under its own relative name instead, so the tree runs as the inputs did, and no module takes one of those names. |
| `-f, --force` | Overwrite the files in `DIR` that this run writes and remove the ones a previous run left there. Input files are never overwritten. |
| `--unsafe` | Use the unsafe lane (see below). |
| `--modern BASELINE` | Opt-in: remove core-js polyfills of features that are native in `BASELINE` (see [Modern mode](#modern-mode)). |
| `--libraries SRC` | Library fingerprints to match (repeatable): `cache` (the default: the built-in tables plus the collection `untwist libraries update` cached, when there is one), `builtin` (the built-in tables only), `none`, a collection directory with `collection.json`, one `.table.gz`, or an `http(s)` URL of a collection. A collection loads only the shards whose fingerprint filter the program hits at least three times; with a URL only those shards are downloaded (and kept in the cache). The built-in tables are core-js and the Babel, swc, tslib and regenerator-runtime helpers; a binary built with `--no-default-features` leaves core-js to the collection. |
| `--library-imports` | Opt-in, needs `-o`: an unpacked CommonJS module that is a whole, unpatched file of a library package (an exact whole-module match against a collection's complete-module rows) is handed to npm, and `package.json` pins the versions; run `npm install` in the output directory before running it. A module at `node_modules/PKG/FILE` is not written (npm installs the file there); one elsewhere becomes `module.exports = require("PKG/FILE")`, which fails loudly until the install. A module is replaced only when all its requires go to replaced modules of its own package, it reads no bundler state and no wrapper `arguments`, and one version fits every replaced module of its package; nothing is replaced unless every module under `node_modules/` is, since npm install removes or overwrites the rest. Complete rows come only from shards that mark them checked (the package file names nothing a bundler substitutes, such as `process.env.NODE_ENV`, and node resolves the specifier to it), so older collections replace nothing. The JSON report lists `library_imports {replaced, kept, pins}`. See [what Untwist guarantees](docs/guarantees.md#options-outside-the-promise). |
| `--types[=jsdoc\|ts]` | Experimental, opt-in: annotate only types that hold for every value on every run, as JSDoc (the default) or TypeScript (see [Proven types](#proven-types)). |
| `--restore svelte` | Opt-in, needs `-o`: also write each compiled Svelte 5 component back as a `.svelte` file (see [Svelte restore](#svelte-restore)). |
| `--restore solid` | Opt-in, needs `-o`: also write each compiled SolidJS component back as a `.jsx` file (see [Solid restore](#solid-restore)). Both frameworks: `--restore svelte,solid`. |
| `--rename MODE` | `none` (default), `mangle`, `simple`, `smart` or `unique`. `-m` is short for `--rename mangle`. |
| `--no-deobfuscate`, `--no-unminify`, `--no-unpack`, `--no-jsx` | Skip a stage. |
| `--split-hoisted` | Also split Rollup/Vite scope-hoisted bundles, when the split provably keeps behaviour. |
| `--split-assume-modules` | With `--split-hoisted`: assume the split tree is ES modules for reading and for running in node, so `document.currentScript`, classic-script load timing and sloppy-mode top-level semantics are not preserved. Lifts the `currentScript` refusal, splits a bundle that sits inside an outer wrapper function, and makes every Rollup commonjs wrapper its own module while everything else stays in the entry. See [known divergences](docs/known-divergences/unpack.md). |
| `--single-file` | Write every unpacked module into one file, with a banner per module. |
| `--view-split DIR` | Opt-in, for an output that stays one file (a bundle untwist does not unpack, such as a webpack module table kept whole in the default lane): also write a read-only view of it into `DIR`. `index.json` and `index.md` list the units with their line and byte ranges in the real output: the bundler runtime, each module of a module table, Rollup commonjs wrappers, and groups of top-level statements, each labelled with the library the collection matched where one package covers it. Every `units/NNN-<kind>-<id>.js` file is those lines cut out as they are under a one-line banner; the unit files do not run on their own. The output is the same with or without the flag, and `--report json` carries the index as `view_split`. |
| `--source-type KIND` | Take every input as a classic `script`, an ES `module` or a `commonjs` module instead of going by the extension (`.mjs` is a module, `.cjs` is CommonJS, other files may be a script or CommonJS). |
| `--source-map [file\|inline]` | Emit a source map from the output back to the input. `file` (default, needs `-o`) writes `<file>.map` next to every written file with a `sourceMappingURL` comment; `inline` embeds the map as a data URL. Unpacked modules get one map each. The code itself is the same with or without the flag. |
| `--input-source-map PATH\|inline` | With `--source-map`: the input already has a source map (a file, or its inline data URL); map through it to the original sources. A source that is absolute, has a scheme or climbs out with `..` is written as `input-map:///<name>`; the input map's `sourceRoot` is joined into each source first and not copied. |
| `--wasm-check off\|on\|auto` | Look for wasm modules embedded in the output. `off` (default) only prints a note when the output may hold one; `auto` finds a byte array or base64 text that holds a whole module with imports or exports, writes it to `wasm/` and names its glue (feature-detect probes are left alone); `on` reparses every output to look, which can be slow on large files. |
| `--wasm-dir DIR`, `--wasm NAME=PATH` | Supply wasm modules the input loads from elsewhere, so their import and export names can name the glue. This works with every `--wasm-check` mode. |
| `--fetch-wasm`, `--wasm-base URL` | Download the wasm modules nobody supplied. Nothing is fetched without this flag. The URLs come from the input, so each one is printed before it is requested, and one run fetches at most 16 modules, 64 MiB and for 120 seconds. Redirects are followed three times at most. A host that resolves to a loopback, link-local or private address is refused, and no proxy from the environment is used. |
| `--fetch-wasm-local` | With `--fetch-wasm`, also fetch from loopback, link-local and private addresses, for input that loads its wasm from your own machine or network. |
| `--disable PASS` | Turn off individual passes; `--list-passes` prints them all. |
| `--report text\|json` | Print what every stage and pass did. `-v` is short for `--report text`. The JSON form carries `schema_version`; [docs/report.md](docs/report.md) has its schema and compatibility rules. |
| `-j, --jobs N` | Process up to `N` inputs in parallel. The output does not depend on `N`. |
| `--max-memory SIZE` | Memory the inputs being processed may use (the texts the run holds are not counted), such as `512MiB`, `8G` or `unlimited` (default `4GiB`). At three quarters of it an input stops its passes and keeps the output so far, with the note `budget-memory`; at the full size that input is stopped and passed through unchanged, whatever its passes are doing. `--report` shows the budget and the peak. |
| `--timeout SECS` | Wall-clock seconds processing the inputs may take (default: no limit); writing the output and `--fetch-wasm` are not limited by it. At the limit every input stops its passes and keeps the output so far, with the note `budget-time`; an input still running a while later is passed through unchanged. |
| `--fuel N` | Interpreter steps a string-array decode may spend before giving up (default 50,000,000 plus 500,000 per distinct decoder call, at most 1,000,000,000; 1,000,000,000 with `--unsafe`). All decodes of one input share a pool of 32 times that per-decode figure or 2,000 steps per input byte, whichever is larger; once it is spent the remaining decodes are left encoded with a note. |

When an input stops its passes at a budget and keeps the output so far, that output still runs like the input: every rewrite in it was proven on its own.

`untwist --help` lists every flag.

The library collection lives in a cache (`$XDG_CACHE_HOME/untwist/libraries`, or `~/.cache/untwist/libraries`; `UNTWIST_LIBRARY_CACHE` overrides it). Only these commands and a `--libraries` URL use the network:

| Command | What it does |
| --- | --- |
| `untwist libraries update [--url URL]` | Fetch `collection.json` (default `https://untwist.dev/libraries/`) and every shard and filter file it names that the cache lacks, check each against its size and SHA-256, and remove the cached files it no longer names. A collection for another shape epoch is refused. |
| `untwist libraries status` | Print the cached collection's version, shape epoch, source URL, and how many of its files are present. |
| `untwist libraries clear` | Remove the cached collection. |

Each release builds the collection from the pinned package list in `tools/library-collection/selection.json` (npm resolved as of the day after the list was taken, pinned bundlers, the release's own untwist), serves it under `https://untwist.dev/libraries/` and attaches it to the GitHub release as `untwist-libraries-<version>.tar.gz` with its SHA-256; unpack it and pass the folder to `--libraries` for offline use.

### WebAssembly

untwist never runs or rewrites a wasm module; it reads only its import and export names (and its
name section, when it has one) to name the JS glue around it. Each name is taken only after a
check that every import key and export read in the glue exists in the module; a module that does
not match gives a warning and names nothing. Embedded modules are found with `--wasm-check`, and
modules loaded from elsewhere are supplied with `--wasm-dir`, `--wasm` or `--fetch-wasm`. An
embedded module is written to `wasm/` and its literal stays in the code; only a `data:` URI passed
straight to `fetch(...)` is replaced by the path of the written file. In a classic script the
glue's top-level `var` and function names keep their names, because other scripts can reach
them, and so do a sloppy-mode block function and the `var` of the same name that it writes (or
code outside the block that reads the function's name). In a
webpack bundle the names reach the module files that import from or export to the wasm module,
and the same names are applied to the combined `deobfuscated.js`. That includes wasm-bindgen
glue (bundler target) in webpack 4 and 5 bundles that reaches the module through
`import * as wasm`, directly or handed over with `__wbg_set_wasm`: a wrapper that calls one
export, which no other function calls, takes that export's name. Glue and module given as
separate input files are not linked. For Emscripten glue whose
module has no name section, exports are named from `Module._name` wrappers and the export kind
(`wasmMemory`, `wasmTable`). Minified import names like `a.a` say nothing about the function
behind them, so an import is named only when its function has the shape of an Emscripten library
function (`HEAPU8.copyWithin(dest, src, src + num)` is `_emscripten_memcpy_big`) and the module's
import has that function's signature. Such a module must also have every import the glue
provides and no import the glue leaves out; otherwise nothing is named.

Exit codes: `0` success; `1` an error, a parse error (output is still produced) or a panic in a
pass; `2` a file this run would write already exists in the output directory (use `-f`); `3` an
input was too deep to process safely and was passed through unchanged.

On Unix the pipeline runs in a worker process, so an input that crashes it (a stack overflow or a
failed allocation) is passed through and the rest of the run is kept. Windows has no worker: the
memory and time limits still stop an input and pass it through, but a crash ends the whole run
without output.

## Safe and unsafe lanes

By default Untwist runs in the **safe lane**. A rewrite is made only when it can be proven from
the program text. A string-array call is decoded only if nothing in the program can change what
the decoder returns at that point: no patched built-in it relies on, no alias that reaches the
array or decoder before the rotator runs, no code that is built at run time from strings. When
the proof fails, the call stays in place and the report says why. The output behaves like the
input.

The safe lane rests on a few stated premises about code it cannot see. One input file is a closed
program. Several classic scripts given in one run share one global scope, as scripts on one page
do: a top-level `var`, function, `let`, `const` or `class` of one is treated as read and written by
the others when another input names it (a free reference or a top-level declaration of its own) or
reaches globals through a computed key or code text, and is then not inlined away, removed or
renamed, in both lanes; a string array, decoder, decoder alias or protection named that way is kept
and nothing is decoded through it. A built-in name (`eval`, `String`, `atob`, ...) that another input declares at its top level, assigns as a bare name, sets as a property of the global object (`this.X =`, `globalThis.X =`, `window["X"] =`, a definer such as `Object.defineProperty(globalThis, ...)`), or declares or assigns in a code text it runs (`eval`, `(0, eval)`, `Function`, a timer string) is not the built-in for any input, so no fold relies on it. A global-object write with a computed key, or a code text that is not a literal, counts for every name. In the default lane an input whose own built-in scan is not clean (it uses a built-in, the global object or a code runner outside the listed harmless shapes, or patches a built-in member) counts for every name of every input, and no input folds a built-in call (`" x ".trim()`, `["a", "b"].join("")`, `String.fromCharCode(...)`) unless the built-in scan of every input is clean. In the default lane a top-level binding of one input that another input names (assigns, redeclares, reads, or uses as a key) is not read from its initialiser when the first input is judged, so a key, holder, member name, field or element another input may rewrite counts as unknown; a call on a value that comes from another input's function is judged as a possible code runner; and `new F()` is a fresh object only when `F` is used only as a callee and its `prototype` is never assigned anything but a plain object literal. A refusal for this cause names the input, and the line when one statement is the cause. The default lane also assumes no input hands code text to a DOM API that evaluates it (`document.write`, a `javascript:` URL, a script element's text, an event-handler attribute string). Renaming never renames a classic script's top-level bindings in the safe lane. Under `--unsafe`,
when two or more classic scripts are given or another input may observe the global object's
names, they keep their names too (`--rename unique`, whose counter is shared by every input,
still renames them when only other scripts are the reason), and no input's new top-level name is a
name another input binds at the top level, reads free or uses as a key. Inputs that share no names
come out as they would alone. A module (a file with `import`, `export`,
`import.meta` or top-level `await`) is closed apart from its exports. Code from outside the file
(`require` results, host functions, scripts not given to Untwist) writes no built-in. A literal `require("node:path")`, `require("path")`, `require("node:url")` or `require("url")`, or a static import of one of them, returns node's own module, and a call of one of its listed exports returns a primitive or a fresh value, never the global object (the default lane uses this only for a never-written binding of the real `require`, or of a webpack external left as one, that is read for nothing but listed exports). It also does not depend on
the names the obfuscator picked for the string array and its decoders, because that code was
written before those names existed. So when such code is handed a value that may hold the global
object, the machinery can still be removed. Outside code that prints that value still counts as
observing it (`require("util").inspect(globalThis)` keeps the machinery). A removal that relies
on this premise says so in the report (`the machinery was dropped under the outside-code
premise`). Nor does any code give `Object.prototype` an accessor for a key the obfuscator
generated, so storing an object under such a key runs no code. Nor does any code give
`Object.prototype` a property, data or accessor, named like a module id, a chunk id or a require
request of a bundle whose runtime looks modules or chunks up in a plain object (webpack 4 and 5
and their chunks, browserify, Parcel, Turbopack): such a runtime would find that property in its
`{}` cache, module map or installed-chunk table instead of the module or chunk, while the written
files are loaded by node; unpacking does not check for such a write. Nor does any code replace `Function.prototype.call`, `apply` or `bind`:
those runtimes start their modules through `.call` (webpack 5 only where a module uses `this` as its
exports), which node's loader does not use for a written file. Nor does any code reach node's
module objects or loader through `process` taken as a value (`var p = process; p.mainModule`,
`globalThis.process.mainModule`): a module that names `process.mainModule`, `process.getBuiltinModule`, a
computed member of `process`, or requests the `module` or `process` built-in is not split, but an
alias is not followed, since most bundles pass `process` around. And
no value the program tests is `document.all`, so `x != null ? x : y` becomes `x ?? y`: the two
differ only for that object, which compares loosely equal to `null` without being nullish. Nor does any code read a function's caller through `.caller`, `arguments.callee.caller` or a stack frame (`Error.prepareStackTrace` call sites with `getFunction()` or `getFunctionName()`) to observe which function called it (the non-standard `Function.prototype.caller`; strict code cannot): inlining a control-flow object's call proxy removes the proxy's frame, so such a read would see the function that held the call instead of the proxy. The default lane also assumes obfuscator.io's self-defending check would pass on the input: removing the trap may make an input that would trap (for example one reformatted after obfuscation) run normally. It decodes js-confuser's concealed strings the way `TextDecoder` reads them, so it assumes the host has `globalThis.TextDecoder` (node 11 and later, every current browser), which is the branch js-confuser's `bufferToString` takes there. It removes a js-confuser integrity check (a function that hashes another function's source text and hangs on a mismatch) only after hashing that source text itself and finding the expected value, and assumes no code reads or writes the property the check caches its hash under, a key js-confuser generated that the file names nowhere else. It removes js-confuser's tamper-protection probe (a function that deletes an array's `length` and hangs if that throws) only from sloppy code, where the delete returns `false` and the probe does nothing, and removes the native-function check the probe clears only when nothing else names it or reaches it through the global object or code text. It does not assume an obfuscator.io domain lock would pass: the lock reads the host's `document` and `location` and enumerates the global object's names, so the default lane keeps it, the protections registered with it and the machinery it can see, and says so (`a domain lock was found …`); `--unsafe` assumes the lock passes and removes it. The default lane keeps a protection that may still run, one it cannot read or prove inert (a self-defending callback is inert only when the built-in scan proves that nothing in the program can replace a built-in member the callback calls or read the RegExp legacy statics its searches change), and when that is a block registered through a call controller or a debug-protection timer it keeps every block registered that way and every debug-protection timer with it, including another layer's console silencing, because removing one layer's silencing and keeping another's changes what the program prints, and removing the silencing and keeping a timer, or the reverse, changes what it prints or whether it keeps running. It assumes the host clock reads a year from 0 to 9999, so the separators and `GMT` in node's `Date()` text sit at fixed positions and JSFuck's `G`, `M` and `T` decode. Untwist also assumes no debugger or inspector session changes the program's values while it
runs; every lane and every proof rests on this.
[`docs/known-divergences/deobfuscate.md`](docs/known-divergences/deobfuscate.md) lists every
premise.

The safe lane never changes the `name` of a function or class unless you ask for renaming. Built-ins
and the host read `name` with no key in the program (`Error.prototype.toString`, WebCrypto
algorithm objects, DOM sinks), so whether a program reads names cannot be decided from its text:
every pass and every unpack rewrite keeps each function's and class's `name`, writing
`(0, function () {})`, `{ old: fn }.old` or `let renamed = class old {}` where a value would
otherwise gain or lose one, and leaving the code as it was (or the bundle whole) where no such form
exists. With `--rename` (any mode), a function's or class's name, and anything derived from it
(`Error.prototype.toString`, host APIs reading `name`), may change: renaming the binding that gives
the name is what was asked for. The renamer still keeps, as a best effort, the name of a function or
class when it sees the file read `name` (`.name`, a computed key that is not a number, a numeric
loop counter or a literal naming another property, reflection, copies of own properties, code text),
but that is not a promise. The other passes keep names under `--rename` as they do without it, so a
function a pass moves keeps the name it had.
[`docs/known-divergences/rename.md`](docs/known-divergences/rename.md) has the details.

The **unsafe lane** (`--unsafe`) makes the assumptions webcrack makes: built-in objects are not
patched, even when the program visibly patches one, a direct `eval` reads and writes no local
variable (the lexical passes still refuse a program whose `eval` may), a built-in prototype that the
program reaches through a value it reads (`[].__proto__`, `o[key]`, `Reflect.getPrototypeOf(x)`)
is not patched through that value, no code observes a classic script's top-level `var` or
function through the global object or by its name other than in the ways the scan sees (so
renaming may rename them; the safe lane never does). The scan sees property reads off the global
object and code built from text: a literal text that names a top-level binding, a text that is
not a literal, or a text that may hand back a code runner (`Function("return eval")()(s)`,
`Function("return Reflect.set")()`, a `constructor`, a timer) keeps every top-level binding's name, `let`, `const` and `class`
included, as does a read of the global object by a key the scan cannot resolve, and no new
top-level name is a word that a string of the file spells, also when the string is joined
through a constant binding (`Function("return typeof a")`). A value read by a key the scan
cannot resolve is not taken to be a code runner, so calls made with it are not judged as code
text (a runner read by name or by a key the scan resolves still is). No code observes or
replaces the obfuscator's machinery, protections or decoder aliases through the global object,
reflection or global code text (so a top-level string array, decoder, decoder alias,
self-defending or debug-protection binding of a classic script is removed, and calls through it
are decoded, even when the program enumerates or tests the global object's names, reads or writes
them by key, through `Object.assign`, `Reflect.set`, `Object.defineProperty` or a loop over keys,
or runs code text through any runner, `(0, eval)`,
`Function`, a timer string, or a runner that code text hands back such as
`Function("return eval")()(s)`). A string-array rotator is assumed to reach its checksum, so a
unit no call uses is removed even when its rotator would loop forever, and the output then finishes
where the input hangs. An argument of a decoder wrapper call runs no code and throws nothing when it is coerced (an object with its own `valueOf`, a Symbol under `+`), so a wrapper that does not use that parameter drops it; a name no declaration binds, a `let`, `const` or `class` binding that may be read in its dead zone and a parameter read inside its own parameter list still keep the call. No function declared in a block or directly in an `if` clause
overwrites a decoder alias, a decoder wrapper or a constant used as a decoder argument through
Annex B hoisting, and no direct `eval` redeclares one in its own scope (`var d = dec;
{ function d() {} } d(1)`, `var d = dec; if (1) function d() {} d(1)` and
`var d = dec; eval("function d() {}"); d(1)` are each decoded as a call of `dec`). No code reads the RegExp legacy statics (`RegExp.$1`, `lastMatch`, `input`, ...) after a removed self-defending callback's regexp searches would have changed them; the default lane keeps the block when the program may read them. A few passes that rest on
heuristics are allowed to run. These are `template-literals` and JSX reconstruction (`jsx`, `jsx-new`).
No code reads the `name` of an anonymous function or class, so the unsafe lane drops the
`(0, function () {})` forms the safe lane writes, and such a function may take the name of the
binding or property it is assigned to (a js-confuser control-flow scope member lifted to a `let`
gains that member's name).
No code reads the `length` of a function whose parameters js-confuser's variable masking turned into
one rest array (`function f(...a) { a.length = 2; return a[0] + a[1] }`), so the unsafe lane gives
every such function named parameters and locals back, which changes its `length` from 0; the
default lane does so only for a function that is never used other than called, and only when no
code may give `Array.prototype` an element the rest array would read through a hole.
No call the scan cannot see passes a value into a parameter that js-confuser's string concealing
took for a getter or decoder (`function f(a, g) { if (!g) { g = function (i, n) { ... } } }`), so
the unsafe lane decodes that getter's calls also when `f` is a method or is passed around as a value;
the default lane does so only when `f` is never used other than called without those arguments.
Under `--unsafe`, js-confuser's concealed strings are also decoded when control flow flattening moved
their getters, decoders and `bufferToString` into functions bound to `let` names: the lane's
premises that the obfuscator's machinery is not observed through the global object and that the
built-ins are not patched let the getGlobal result stand for the global object and its `TextDecoder`.
AfterPack's light preset wraps the program in arrow functions whose arguments spell
`String.fromCharCode`, `split`, `map`, `join` and `charCodeAt` out of coercion characters
(`({}+"")[12]`), and its string decoders read those built-ins each time they run. The default lane
decodes them only when the built-in scan, run on the program as it reads once decoded, proves that
nothing in it can replace a built-in, and only when no statement but bare declarations runs before
the wrapper. For that scan only, AfterPack's built-in helpers (`((G) => ((rc) => (c, a) => rc(c, a))(G
&& G.construct))(globalThis.Reflect)`) are read as the built-in they forward to, `Reflect.construct`
of an array literal as `new`, and `RegExp` of string literals as `new RegExp`: a program that
writes the built-in after the helper captured it shows that write to the scan either way; the unsafe lane decodes them on its premise that the built-ins are not patched.
The decoders read nothing but their parameters and their own locals, so in that scan a write to
the global object counts only under a key that names a built-in, a global-object alias
(`window`, `self`, ...), `__proto__`, or a key it cannot read; `globalThis.greet = greet` does
not keep the strings. The scan also reads a constant whose value is a decoded string through
literal conditionals, `0 || x` and `(0, x)` as that string, `[x][0]` and `([x] || [n])[0]` as `x`,
and `true ? a : b`, `0 || x` and `1 && x` as the operand they take.
Both lanes then drop the wrapper and write `globalThis` for its global-object parameter when no
binding named `globalThis` exists and nothing assigns or deletes it, as a name or as a property of
that parameter, of `this` or of `globalThis`; a computed key counts unless it is a string literal
or a constant whose string value the scan knows, a literal or a decoded string, other than
`"globalThis"`. Engine messages print the source of a callee that is
not provably a function, a `new` target, a tag, a spread or iterated value and a destructured
source (`G8(...) is not a function`), so a decoder call there stays a call, and the wrapper with
it, unless every call whose printed callee holds it provably reaches a function: a method that
`String.prototype` or `Array.prototype` has (`padStart`, `split`, `map`, `join`, ...), named by a
constant key, on a decoded string, a string or array literal, or the result of such a call whose
type is known (`[1, G8("x")][G8("map")](f)[G8("join")](",")`); `split`, `match`, `replace` and
`replaceAll` have a known type only when their first argument is absent, a string, a regex literal
or a `RegExp` made from strings by AfterPack's forwarding wrapper
(`((rc) => (p, f) => rc(p, f))(globalThis.RegExp)`, also boxed or behind opaque tests, which this
proof reads with the opaque values the fold below proves), since another value may take the call
over through `Symbol.split`, `Symbol.match`, `Symbol.replace` or an own `exec`. The default lane relies on the
built-in scan that already gates the decode; a callback the method rejects is reported by value
(`number 5 is not a function`), not by source. The parameter is written as `globalThis` in a
failing callee too, so an engine message may quote `globalThis.note` where the input's quotes
`Q.note` ([deobfuscate](docs/known-divergences/deobfuscate.md)). Decoding runs the decoders once per distinct call
text, all calls of one envelope share one evaluation budget, and a call that exhausts it ends
decoding for the calls after it.
The medium and harder presets put that wrapper inside an arrow called without arguments and give
the decoders extra numeric key parameters (`eH("I-zaKN)", 526465, 344619)`); once the opaque value
and key below are folded, the arrow holds only the wrapper call, and both lanes decode and unwrap
it the same way. The folded opaque tests leave conditionals with literal tests around that call, its
callee and single decoders (`true ? (false ? 656 : (bM, SI) => {...})(..., true ? (U6) => ... : 0) : 0`);
both lanes read such a conditional as the branch its boolean or number test takes, and drop it with
the wrapper. A test that is not a literal keeps the wrapper.
When a read of the opaque value stays because the engine would print it (below), its statements stay
in front of the wrapper call; both lanes then decode and unwrap the call in place behind them, and
fold the opaque value once more with the strings decoded. A callee then counts as a function when
it is a binding assigned a function once, by a statement that every read follows in the same
statement list and function, when no declaration writes it too (an initialiser, a `for-in` or
`for-of` head, a pattern) and it is not a parameter of a sloppy function with simple parameters,
which `arguments` may write (a top-level binding only under `--unsafe`, when no other input names
it, nothing writes the global object under its name or under a key the scan cannot read, and the
global object appears only as the object of a member that is not one of its own aliases:
`globalThis`, `window`, `self`, `global`, `this` where it may be the global object, read as a
value or through `.globalThis`, `.window`, `.self`, `.global`, `.frames`, `.parent` or `.top`,
keeps the read, and so does a call of one of its members, which hands it over as `this`, unless
the member is a built-in function that ignores it: `parseInt`, `String`, ...; a class's `extends`
expression and computed keys count with the `this` around the class), or, under `--unsafe`,
`globalThis[k]` with `k` a constant string that names a callable built-in.
AfterPack's medium preset opens a function with a counter and its incrementer
(`let Fv = 0; const ug = () => Fv = Fv + 1 | 0;`) and routes values through arrow calls that copy
them from parameter to parameter, stepping the counter between copies. Both lanes drop the steps
when nothing else reads the counter and every call of the incrementer stands alone as a statement
or a discarded comma operand, then drop the counter. An arrow call with no arguments whose body only
copies a value between its own parameters and locals becomes the value when nothing in it reads
those names; the default lane keeps the call when the value is an anonymous function that would
lose the name of the parameter it was assigned to, which the unsafe lane's name premise allows.
The same function then computes an opaque value from `globalThis.undefined`, `NaN` or `Infinity`
(`i3 = +globalThis.undefined >>> 4`, or a branchy expression over `i3` itself while it is still
`undefined`) and a key from it (`m = i3; m = m * 4885 + 34609 >>> 0; ...`). These properties
cannot be changed, so when the leading statements of the function are only such arithmetic, both
lanes compute the values, write them for every later read when nothing outside those statements
assigns the names, and drop the statements. Both lanes need the global `globalThis`, not a binding
of that name; the default lane also needs the function to be an arrow called as the program's first
statement after bare declarations, or the built-in scan to prove that nothing in the program can
replace the global `globalThis`; the unsafe lane takes that from its premise that the built-ins are
not patched. A parameter, `arguments` or a name a sloppy block function may overwrite is never
taken for such a value. Engine error messages print the source text of a callee, a `new` target,
an iterated value and the source of an array or object pattern (`m is not a function`,
`Cannot destructure property 'a' of 'm' as it is undefined.`), so both lanes keep a read there, and the statements
it needs, unless the call provably reaches a function: one declared or bound to a function
literal, or, in the unsafe lane, a built-in such as `RegExp`, `isNaN` or `Reflect.construct`, or
the function a call of the built-in `Function` returns. The counter
steps above stay in such a place for the same reason; the counter's other steps still go, since
nothing reads the count. The unsafe lane takes as a premise that no code reads how such a message
spells the opaque test, an opaque predicate pick or a copy chain, so it folds `k ^ C || x` to `x`,
picks `y` from `((k * (k + 3) % 2 | 0) !== 0 && [x] || [y])[0]` when the key's value makes the
test false, and collapses a copy-chain call in a callee, a `new` target, a spread, a `for-of`
source or a destructuring source too: the same error is thrown at the same point, and only its
quoted text changes (`b[sk] is not a function` for `((k ^ C) || b)[((k ^ C) || sk)] is not a
function`). A pick that is itself the callee keeps its array, which is the call's `this`, and so does
the operand of `typeof` or `delete`. A
tagged template's tag and a `yield*` operand keep the read in both lanes.
A conditional in one of those places prints as `(intermediate value)...` whatever its test, and a
`for-of` prints a literal-test conditional that way but not one whose test is a read, so no lane
folds a conditional there (only a callee that picks a function literal or a declared function
nobody writes, and only when the call's own result is not printed in turn: `g()()` or
`g().c()` print `g(...)`), and the opaque read in the test of a conditional a `for-of` iterates stays.
A `||` or `&&` there prints its own source (`(0 || u) is not a function`), and so does one nested in
a printed member key, operand or array, so no lane folds it either, under the same callee rule; a
`new` target folds only to a plain function or class literal. The unsafe lane, which assumes the built-ins
unpatched, still folds one inside a string that calls a `String` method (`(a ? "x" : "y").includes(c)`)
or inside an array literal that is iterated, destructured or calls an `Array` method, since none of
those can throw there, unless the method call's result is itself called, constructed, iterated or
destructured, which prints the call (another such method of the string or array it returns,
as in `[a ? x : y].map(f).join(",")`, is still fine).
With the opaque value folded, the medium and harder presets' state machines
(`let s = 2; while ((s ^ 0) !== 3) s = (s ^ 0) === 1 ? (b(), 3) : (s ^ 0) === 0 ? (a(), 1) : ...`)
are plain sequences. Both lanes replace the loop by the branches' statements in the order the states
run when the state starts at a number, every branch ends in a number, a choice `c ? 4 : 7` between
two numbers or an arrow called at once that only throws, no state can be reached again and
nothing but the loop reads or writes the state, which is a `let` or `var` inside a function and
not one of its parameters (`arguments` would see it). A choice becomes an `if`, whose arms meet
again at the nearest state both reach, a throwing branch becomes `throw`, and a state that ends the
loop from inside an arm becomes a `break` out of a labelled block around the whole machine; a
graph that would need a state written twice keeps the loop. They
look once, and only in a program whose opaque value they have just folded.
The same presets write loops as calls of helpers that run a step arrow until it returns a sentinel
(`const U = [][0], C = {}, B = {}`; `for`, `while`, `do`, `for-in` and `for-of` helpers) or as a
self-applied arrow under a trampoline (`run(((d) => d(d))((r) => i < n ? ... : U))`). Once the
helper or the dispatcher is recognised exactly, the cleanup stage (once, and only in a program
whose AfterPack strings or opaque value were just undone) writes the loop back with
`continue` for `C` and `break` for `B`, when every value the step returns is one of the sentinels
(a block-bodied step may end in `if (...) { ...; return x; } else { ...; return y; }`), it writes
no parameter and declares no `var` or function, and drops the helpers and sentinels nothing reads
any more. A loop that returns from its function is written `const R = each(...); if (R !== U)
return R[0];`, its step returning `[v]`; when `R` is a `const` or `let` read only there, the pair
becomes the loop with `return v` in the step. A call is kept when it may run before the helper and
sentinels are initialised (it must come after their declarations and inside the statement list
that holds them, so not in a later `switch` case, and when it sits in a function declared directly
in that list, which is created before the list runs and may be called from it, the list must not
be a `switch` case, whose function declarations a case test or another case can call first, and
every statement up to them must run no code and so throw nothing: an assignment there counts only
when its target is a `var`, a parameter or a `let` declared before it in that list; a function
or arrow made by a later statement, such as a bundle's module function, exists only once they are
initialised), when the moved arrows name `yield` or `await` or hold a
label, or when the `next` arrow of a counted loop makes a closure. A `for-of` over anything but an
array or string literal iterates a `const o` holding the value, so a value that is not iterable
still reports `o is not iterable`; a top-level helper or sentinel that another input names is not
dropped. A helper bound as `(0, (t) => ...)`, which the default lane keeps so the
arrow does not take the binding's name, is recognised the same way. The default lane needs the built-in scan to prove that nothing writes
index 0 of `Array.prototype` or `Object.prototype`, so `U` is `undefined`; as for the decoders,
that scan reads AfterPack's built-in helpers as the built-ins they forward to, and also reads a
`const` bound to a string literal as that string. The unsafe lane takes it from its premise that
the built-ins are not patched.
A Closure Compiler class (a constructor joined to its parent by `$jscomp.inherits`) is only
constructed, its constructor and methods are called with an object as `this` and none of their
writes fails silently, and no code lists its keys, inspects it or reads `superClass_` through a
value the scan does not see, so the unsafe lane writes it as a `class`; a call without `new`, a
`for...in` loop or a constructor or method that strict code would run differently keeps it.
A Closure Compiler generator (`$jscomp.generator.createGenerator`) or async program
(`asyncExecutePromiseGeneratorProgram`) becomes a `function*` or an `async` function under the
same generator and async assumptions as the other compilers' helpers: no code inspects the
generator object, and no code depends on how many microtask ticks an `await` takes.
A Closure Compiler template object becomes a tagged template under the unsafe lane's assumption
that no tag lists the keys of its strings or compares `strings.raw` with `strings`.
`dead-code`, which deletes branches behind constant comparisons, runs in both lanes.
`fold-pure-calls` also folds calls to a pure helper that is passed around as a value or that the
program could rebind through a key it cannot resolve.
A Metro bundle whose file does not hold Metro's own `__d`/`__r` runtime is unpacked on the trust
that those names are Metro's.
A function's caller (`.caller`, `arguments.callee.caller`, a stack frame's `getFunction()`) is
the bundle's own function in the bundle and node's module wrapper in a written file. The safe lane
splits a bundle only when no code can see that frame: every function in the bundle's input is
strict code and every written module file is strict (an ES module, or a file that starts with
`"use strict"`), because V8 gives `null` for the caller of a function called from strict code and
`undefined` for `getFunction()` on strict frames. Bundles with sloppy code, which covers most
webpack 4 and CommonJS bundles, are kept whole in the safe lane. The unsafe lane assumes no read
of a function's caller or arguments reaches a bundled module's function and splits them anyway.
The unsafe lane also splits a bundle whose modules import files given beside it, on the premise
that the inputs given beside a bundle are the files its relative imports load and that the bundle's
input is not imported back by name; the safe lane keeps any bundle with a relative `import()`,
`import` or `export … from` whole. It assumes no code text (`Function`, indirect `eval`, a timer
string) reaches `import()`, node's module objects or loader, and that the program does not read its
own file name or the main module's path (`import.meta.url`, `__filename`, `require.main`,
`process.argv`); the safe lane refuses those. Both lanes assume no code reads file names out of a stack trace (`new Error().stack`).
An input that may read its own file is passed through unchanged in both lanes, since any rewrite
changes the bytes it reads (a self-hash such as BLA's `selfSeal` would then throw): one that reads
its own path (`__filename`, `import.meta`, `require.main`, `module.filename`, `process.argv[1]` and
the like, also through variables and properties that hold it and forms of the same path such as
`new URL(...)`, `path.resolve(...)` or `.replace(...)`) with a call that reads a file
(`readFileSync`, `openSync`, `createReadStream`, `stat`, `fetch` and the like, or a function that
passes its parameter to one) and lets what it read reach anything but a statement of its own or an
unread variable, or that names its own path to a copy or a command (`copyFile`, `exec`, `spawn` and
the like). Running its own text again (`vm.runInThisContext(fs.readFileSync(__filename))`) or node
on its own path does not count, except that the first does for an input taken as CommonJS. A
path spelled out that ends in a script extension (`.js`, `.cjs`, `.ts` and the like, also
`__dirname + "/main.js"`) and `process` taken as a value (`var p = process`, `f(process)`) count as
its own path when the input reads a file. Both lanes assume no code reaches its own file another
way (a path spelled out without a script extension, or held in a variable where nothing else names
its own path, the CommonJS wrapper's `arguments`, a code text Untwist cannot read).
An input is taken as an ES module, as node 22 takes it, when it is named `.mjs`, when its own text
(before any pass runs) does not parse as a script but parses as a module (`import`/`export`,
`import.meta` or a top-level `await x`, also in code a later pass removes), or when it declares
`require`, `exports`, `module`, `__filename` or `__dirname` with a top-level `let`, `const` or `class`,
which node's CommonJS wrapper does not allow. A `.cjs` input is always CommonJS, as in node: its
top-level names live in node's module wrapper, so they are neither properties of the global object
nor shared with other inputs, and a top-level function or literal data declaration nothing reads
is removed (`unread-decoys`). The same pass removes a `var` that is declared once with a literal
value and then only ever assigned literal values in statements of their own, with those
assignments: inside a function in both lanes, at the top level of a CommonJS or module input in
both lanes, and at the top level of a classic script only under `--unsafe`, when no other input is
given and the program shows no way to reach the global object by that name; an input whose own level reads `arguments`, `new.target` or `eval`
is treated as a script or CommonJS. `--source-type script|module|commonjs` picks the goal for
every input instead of the extension. Any
other `.js` input is a script or CommonJS, also one that parses only by calling a global named
`await` (`await (x)`). Untwist decides between script and module from the file extension and the
text only: it does not read the `"type"` field of the nearest `package.json`, so a `.js` file under
`"type": "module"` (or a `.js` file with module syntax under `"type": "commonjs"`) is processed as
node would process it with no `package.json`; name such a file `.mjs` or `.cjs`. An input that
node 22 rejects with a SyntaxError is passed through unchanged with an error: an early error (a
legacy octal literal in strict code, an invalid regular expression pattern, a parenthesised
destructuring target), syntax node 22 does not read (`using`,
decorators, `accessor`, `import defer`/`source`, `assert` import attributes, regular expression
modifiers and repeated group names), and `<!--` in module code. Only the checks that a corpus of
probes run against node 22 shows node also makes refuse an input, so for example a legacy octal
literal directly in a sloppy file's class body, which V8 accepts, is read. An input that node runs
but untwist's parser cannot read (a call as an assignment target, `for (yield of ...)`) is passed
through unchanged with an error that says so, and a function declared directly in an `if` beside a
same-named `let`, `const` or `class` is passed through unchanged because untwist's binder does not
model its scope. The module code of a
bundle in an ES module input is strict, so its written module files get `"use strict"` (or are ES
modules themselves), and when the passes remove the only module syntax of such an input, its
output ends with `export {};` so that node still runs it as a module.
This decodes more on aggressively protected code. It is the right choice when you trust that the
input does not tamper with the runtime, and the wrong one for code written to fool analysis.

Every deliberate difference from webcrack is listed, with the reason, in
[`docs/known-divergences.md`](docs/known-divergences.md), where webcrack is called the reference
deobfuscator.

[`docs/guarantees.md`](docs/guarantees.md) sums up what each lane promises and the premises it
rests on, lists the gates that check the promise against node, and says what every note and
refusal in `--report` means and what you can do about it.

## Modern mode

`--modern BASELINE` removes core-js polyfills when the code will only run on engines that have
the feature natively. It is off unless you ask for it, and `--unsafe` does not turn it on.
`BASELINE` is an ES year (`es2017` to `es2024`), engines and versions (`chrome 120, firefox 121,
safari 17, node 20`), or both; an engine named twice counts with its lower version.

| Year | Engines it stands for |
| --- | --- |
| `es2017` | chrome 57, edge 15, firefox 52, safari 11, ios 11, node 8.0.0, opera 44, samsung 7.0 |
| `es2018` | chrome 64, edge 79, firefox 78, safari 16.4, ios 16.4, node 10.0.0, opera 51, samsung 9.0 |
| `es2019` | chrome 73, edge 79, firefox 78, safari 16.4, ios 16.4, node 12.0.0, opera 60, samsung 11.0 |
| `es2020` | chrome 80, edge 80, firefox 80, safari 16.4, ios 16.4, node 14.0.0, opera 67, samsung 13.0 |
| `es2021` | chrome 85, edge 85, firefox 80, safari 16.4, ios 16.4, node 15.0.0, opera 71, samsung 14.0 |
| `es2022` | chrome 94, edge 94, firefox 93, safari 16.4, ios 16.4, node 16.11.0, opera 80, samsung 17.0 |
| `es2023` | chrome 110, edge 110, firefox 115, safari 16.4, ios 16.4, node 20.0.0, opera 96, samsung 21.0 |
| `es2024` | chrome 119, edge 119, firefox 145, safari 17.4, ios 17.4, node 22.0.0, opera 105, samsung 25.0 |

A year stands for the first engine versions that shipped all of its syntax and built-ins, even
with known bugs (from `@mdn/browser-compat-data`); core-js-compat then decides per engine
whether core-js still replaces a buggy native there. The table is generated by
`cargo xtask modern-table` from the versions pinned in `tools/core-js-compat`.

Only modules that the library fingerprints recognise exactly as core-js are touched. A
polyfill module (`modules/es.*`, `modules/web.*`) is removed when core-js-compat, for the
recognised core-js version, says no engine in the baseline needs it, which also covers the
engines where core-js replaces a buggy native. Proposals (`esnext.*`), modules core-js still
replaces in one of the engines, modules whose exports other code reads, and modules that call
code not recognised as core-js are kept. A module that runs a module that is kept is kept as
well, so a polyfill the baseline needs never loses the call that ran it. Helper modules
(`internals/*`) that nothing uses any more are removed after them. Only core-js code is
removed: the module wrappers, their own variables and the statements that run a removed
module; code around them is never touched. core-js-pure (whose `path` object holds the
polyfills instead of the global object) is detected and left as it is.

In the core-js code that stays, calls of exactly matched helpers become the native form where
it behaves the same in every baseline engine: `wellKnownSymbol("iterator")` becomes
`Symbol.iterator`, `getBuiltIn("Reflect", "ownKeys")` becomes `Reflect.ownKeys`, `hasOwn(it, key)`
becomes `Object.hasOwn(it, key)`, an uncurried method `stringSlice(s, 1)` becomes
`String.prototype.slice.call(s, 1)` (only when core-js does not replace that method in the
baseline), and `isCallable(it)` becomes `typeof it == "function"` only when no browser is in the
baseline (in browsers core-js also accepts `document.all`). `requireObjectCoercible` is left as
it is, since no native form throws the same error. A call is rewritten only where it is used as
a value (not under `delete`), where the built-in's name is not shadowed, and where the helper's
variable is certainly set before the call runs.

The rewritten calls read the engine's built-ins when they run, where core-js read them once when
it loaded (`hasOwn` keeps the `Object.hasOwn` it saw then, an uncurried method keeps the method).
So the output assumes that the program does not replace built-ins after core-js loaded. Removing
a module can also move the first run of a helper module it used to run, which matters only to
code that changes built-ins between the two points.

The report lists every removed and kept module with the reason and every rewritten call
kind, and says that the output assumes such an engine with its own built-ins; the output starts with
a comment saying the same. These are informational notes: one summary line counts the removed and
kept modules (the kept ones by reason), and the playground shows the per-module list in Details,
grouped by reason, instead of in Diagnostics.

Modern mode is part of the CLI, the Rust library (cargo feature `modern`, on by default), the
WebAssembly build and the playground (Settings, Modern baseline), where the core-js table is
fetched only when the input holds core-js code. The CLI binary carries the core-js fingerprints it needs;
a binary built with `--no-default-features` needs a collection with the `core-js` package
(`untwist libraries update` or `--libraries DIR`), and without one `--modern` stops with an error that says so.

Today this covers Rollup bundles built with `@rollup/plugin-commonjs` and `strictRequires`
(the lazy `requireX()` wrappers and the inline wrappers Rollup makes for modules required
once), in one program (with `--split-hoisted` every wrapper becomes its own module and they are
left as they are). Scope-hoisted Rollup output, webpack module maps, esbuild `__commonJS`
bundles and wrappers a minifier inlined into their caller are recognised but left as they are.

## Proven types

`--types` (or `--types=jsdoc`) keeps JavaScript and adds `/** @type */`, `@param` and `@returns`
comments; `--types=ts` writes the output as TypeScript (`.ts`, or `.tsx` when JSX is left). It is
experimental and off unless you ask for it. An annotation is written only when untwist proves
that every value the position can hold, on every run, has that type; everything else stays as it
was. `number` includes `NaN` and `-0`, a literal type is never `NaN` or `-0`, and no annotation is
ever `any` or `unknown`.

What it proves: literals and the closed set of values a local binding is written with, the results
of operators, function returns (an `async` function's as `Promise<…>`), the parameters of a
function whose every call is visible, and the results of built-ins such as `Math.floor`,
`parseInt`, `"".slice`, `[].join`, `/x/.test`, `new Date().getTime()`, `new Map().size` or
`Object.keys(o).length`. A built-in result is typed only when the built-ins scan proves that no code
in the run patches the built-ins it relies on (a whole prototype for arrays, typed arrays, maps,
sets, dates and regular expressions), the run loads no code it does not hold and names no global
outside a short allow-list, and, for a method of an array, map, set, date or regular expression,
the object is made right there or held by a binding that is never written and only ever used
through methods that hand it to no other code (`.length` of an array needs only that the binding
holds an array). A strict function (module code, class code or code under `"use strict"`) takes
its parameter types from its visible calls: `.caller`, `.arguments` and the stack-trace API never
hand one out. A sloppy function does too when, beyond that, the run loads no outside code, has no
`this` that can be the global object, and reads no frame through any value; a write through its
mapped `arguments` (`arguments[0] = v`, `arguments[1]++`) joins that value into the parameter,
and any other use of `arguments` than `.length` or a read at a literal index leaves its parameters
untyped. A function is never treated that way when it is exported, is called with a spread, or is
reached any other way, and no function at all when any input or module of the run can read a
function's frame (`.caller`, `.arguments`, stack-trace functions, a `with` statement, or code text
that could). Under `--unsafe` the types take that lane's premises: built-ins are not patched and
no code outside the run reads a frame, so built-in results and sloppy parameters are typed also
when the run names host globals or loads other code.
A direct `eval` (also through a local binding named `eval`) leaves untyped every binding it can
reach, and in sloppy code it also turns off the types that rest on global names it could shadow
(`undefined`, `NaN`, `Infinity`); a constant-string `eval` that only reads leaves out only the
names it reads. A `with` statement leaves the file untyped, and so does an object literal with a member whose
computed key is `Symbol.<name>` (tsc 7.0.2 reports the type errors around such an object only in
part, and differently from run to run, until a type is written); an operator result is typed only
when every operand is a proven primitive. Script-level `var`s, exported
bindings, objects, arrays, classes and the DOM get no types; an array, map or date is used
only to type the results read from it.

Every proven type is written, also when TypeScript would infer it anyway, unless writing it would
give the TypeScript checker a new error (for example a literal type compared with a value outside
it, which the checker narrows away), so the annotated file checks no worse than the untyped
output under `strict` with `noImplicitAny` off. `--report` counts the annotated positions, how
many of them TypeScript infers anyway, and the refused ones. The flag cannot be combined with
`--source-map`.

A file is written as `.ts` only when its TypeScript parse, stripped of the annotations, is the same
program as its JavaScript parse (`a < b > (c)` is a comparison in JavaScript and a generic call in
TypeScript) and it uses no name node's type stripping rejects (`await`, `yield` as identifiers);
otherwise it keeps its `.js` name and is written untyped. CommonJS files (free `require`,
`module` or `exports`) keep `.js` under `--types=ts` and stay untyped; `--types` (JSDoc) types them.
When split ES modules become `.ts`, the `import`, `export … from`, `import()` and `require`
specifiers that name them are rewritten to the new names, so the tree runs under node's type
stripping and checks with `allowImportingTsExtensions`. When a module loads another by a computed
name, or uses `require` other than as a call with one literal, or `import.meta`, every file keeps
its `.js` name and its untyped text. With `--single-file`, the joined file is TypeScript only when
every part is; otherwise every part is written untyped.

The types run after every other stage, on the final text, so they describe the program untwist
prints. The checks behind this live in `crates/untwist-types/tests` (one row per hazard), in the
node run of the fixtures with every annotation turned into a runtime check, and in
`tools/types-check`, which runs the pinned `tsc` over every annotated fixture output against the
same text without annotations and fails on any new diagnostic. It runs `tsc` three times on each
side (`TYPES_CHECK_RUNS` sets the count) and compares each annotated run with its own plain run,
so a new diagnostic in any one run fails the check, and more runs can only find more.

Known limitation: tsc 7.0.2 may report fewer diagnostics for unannotated code whose types carry
well-known-symbol keys (`[Symbol.iterator]`, `[Symbol.toPrimitive]`, ...), and which ones it drops
changes from run to run. A typed file can then show diagnostics that the plain file's run left out.
The annotations themselves are still true. A file with an object literal keyed by a literal
`Symbol.<name>` is left untyped to make this rarer, but an aliased `Symbol` or a copy of such an
object through a spread is not caught. See
[`docs/known-divergences/types.md`](docs/known-divergences/types.md). `--against-js` also compares each
`.ts` output with the untyped output as `.js` under `checkJs`; the diagnostics it reports come from
renaming JavaScript to `.ts` (in a `.ts` file every parameter is required, an object literal gets a
fixed shape, and so on), not from the annotations, so they do not touch the promise that every
written type holds. JSDoc mode keeps `.js` and has none of them, which is why a bare `--types` and
the playground's first choice are JSDoc.

## Svelte restore

`--restore svelte -o DIR` reads the final output (each input, or each unpacked module) for components
compiled by Svelte 5 for the client, as the compiler emits them (`import * as $ from
'svelte/internal/client'`) or scope-hoisted into a Rollup or Vite bundle, minified or not, and
writes each one as `<Name>.svelte` beside the file that holds it. In a minified bundle the runtime
functions are found by the shape of their code, from a small table built from Svelte 5.0.5, 5.25.12
and 5.57.3 under Terser and esbuild; a function is used only when its shape matches one table row
exactly and nothing else in the bundle has the same shape. It is a view for reading: the
JavaScript output is the same with or without the flag.

The markup is rebuilt from the template strings and the node walk (`first_child`, `child`,
`sibling`), with text, attributes, `class:` and `style:` directives, events, `bind:` (value, checked,
group, this and component props), `{#if}`, `{#each}` (keyed, indexed, destructured, `{:else}`),
`{#key}`, `{#await}`, `{@html}`, `{@const}`, snippets (with parameter defaults) and `{@render}`,
child components with children and `{...spread}` props, `{...spread}` attributes, `transition:`,
`in:`, `out:` and `animate:`, `<svelte:element>`, `<svelte:boundary>`, nested and defaulted
destructuring in `{#each}`, function bindings, and `<svelte:window>`/`<svelte:document>` events. The script gets its runes back (`$state`,
`$state.raw`, `$derived`, `$derived.by`, `$effect`, `$effect.pre`, `$props` with defaults and
`$bindable` and a rest element), and the component's scoped CSS comes back in `<style>` without the `svelte-HASH`
classes (a selector part that was global is written as `:global(...)`).

A component with any statement, call or reference that has no Svelte spelling is left out with a
note (`svelte: Name kept as JS: reason`); nothing is guessed. In a bundle that also covers a reference
to anything declared outside the component other than its child components, snippets and the
`svelte/transition` and `svelte/animate` functions the table knows. Legacy (non-runes) components
are not restored, and neither is a runtime function that Terser inlined into its only caller. The round trip is checked by `tools/svelte-restore/harness.mjs`: every component in its corpus
is compiled, optionally bundled, restored, compiled again and rendered in jsdom beside the
original under the same props and clicks, and the DOM, console output and styles must match.

## Solid restore

`--restore solid -o DIR` reads the final output for components compiled by `babel-preset-solid`
(dom-expressions) for the browser, as the compiler emits them (`import { template as _$template }
from "solid-js/web"`) or bundled by Rollup or Vite, minified or not, and writes each component as
`<Name>.jsx` beside the file that holds it. In a minified bundle the runtime functions are found by
the shape of their code, from a table built from solid-js 1.9.19 under Terser and esbuild; a
function is used only when its shape matches one table row and nothing else in the bundle has the
same shape. A component the minifier inlined into its only caller comes back as its own file. It is
a view for reading: the JavaScript output is the same with or without the flag.

The JSX is rebuilt from the `template()` strings and the node walk (`firstChild`, `nextSibling`),
with `insert()` children (before their marker, appended or alone), attributes and properties from
`effect()` and plain setters (`setAttribute`, `className`, `classList`, `style`,
`setStyleProperty`, `setAttributeNS`, `setBoolAttribute`, `prop:`/`attr:`/`bool:`), delegated and
native events (`onClick`, `onClick={[handler, data]}`, `on:name`, `oncapture:name`), `ref`, `use:`
directives, `{...spread}` attributes, `createComponent()` with getters, `mergeProps` spreads,
children and render functions (`Show`, `For`, `Index`, `Switch`/`Match`, `Dynamic`, `Portal`,
`ErrorBoundary`, `Suspense`, context providers), `memo()` conditions back to `a ? <b/> : <c/>` and
`a && <b/>`, fragments, SVG templates and `textContent`/`innerHTML`. Helpers the component reads
from its module are copied in; module state that several components read (a context, a store) goes
to `shared.jsx`, which they import. In a bundle, a component that reaches into the bundled library
(code the runtime functions use, such as a Terser-inlined `produce`) is kept as JS.

A component with any statement, call or reference that has no JSX spelling is left out with a note
(`solid: Name kept as JS: reason`), and so is a component whose child is left out. The round trip is
checked by `tools/solid-restore/harness.mjs` (solid-js and babel-preset-solid 1.9.19): every
component in its corpus is compiled, optionally bundled, restored, compiled again and rendered in
jsdom beside the original under the same props and interactions, and the DOM, form values and
console output must match.

## Playground

[untwist.dev](https://untwist.dev) runs Untwist in a Web Worker. Paste, drop or open a script and
press Run. You can browse and download the unpacked modules, compare input and output side by side,
read diagnostics and the run report, and edit the output with go to definition, find references
and rename. The output is byte for byte what the CLI gives for the same flags. The source is in
[`web/`](web/README.md).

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

## Building from source

```sh
cargo build --release -p untwist-cli    # target/release/untwist
cargo test --workspace
```

The workspace layout:

| Crate | Contents |
| --- | --- |
| `untwist` | The pipeline and the library API |
| `untwist-cli` | The `untwist` command-line tool |
| `untwist-core` | Parsing, printing and the pass framework |
| `untwist-eval` | Constant folding and the sandboxed interpreter |
| `untwist-deobfuscate` | String arrays, control flow and protections |
| `untwist-unminify` | Unminify and untranspile passes |
| `untwist-unpack` | Bundle detection and module extraction |
| `untwist-rename` | Identifier renaming |
| `untwist-jsx` | JSX reconstruction |
| `untwist-types` | Proven TypeScript and JSDoc annotations for the output |
| `untwist-svelte` | Restores compiled Svelte 5 client components to readable `.svelte` files |
| `untwist-solid` | Restores compiled SolidJS components to readable JSX |
| `untwist-restore` | Shared pieces of the framework restores: template parser, source rewriter, function fingerprints |
| `untwist-libraries-core` | Small library fingerprint tables: regenerator-runtime, tslib, Babel and swc helpers |
| `untwist-libraries-corejs` | core-js 3 fingerprint table (every minor from 3.0 to 3.51) |
| `untwist-wasm` | The WebAssembly build (npm `untwist`) |
| `untwist-regress` | A fork of [regress](https://github.com/ridiculousfish/regress) with a step-budgeted search |

Some tests read a large real-world sample at `fixtures/real-world/game.js`, which is not
distributed with the repository; they are skipped when it is absent. The `cargo xtask diff-*`
harnesses need a built webcrack clone in `reference/` (or set `UNTWIST_REFERENCE_DIR`) and a CLI
built with `cargo build --release -p untwist-cli --features test-hooks`; `cargo xtask obf-options
--webcrack` also needs `npm ci --prefix tools/webcrack`. Test inputs are described
in [`fixtures/README.md`](fixtures/README.md).

## License

Licensed under either of [Apache License 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT) at
your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in
this project by you, as defined in the Apache-2.0 license, shall be dual licensed as above,
without any additional terms or conditions.

Untwist's behaviour follows webcrack, and the fixtures under `fixtures/reference/` come from
webcrack (MIT, Copyright (c) 2023 j4k0xb, see [`fixtures/LICENSE-reference`](fixtures/LICENSE-reference)).
`vendor/regress` is a fork of regress by ridiculousfish (MIT OR Apache-2.0). See [`NOTICE`](NOTICE).
