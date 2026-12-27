# Usage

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
| `--unsafe` | Use the unsafe lane (see [Safe and unsafe lanes](lanes.md)). |
| `--modern BASELINE` | Opt-in: remove core-js polyfills of features that are native in `BASELINE` (see [Modern mode](modern.md)). |
| `--libraries SRC` | Library fingerprints to match (repeatable): `cache` (the default: the built-in tables plus the collection `untwist libraries update` cached, when there is one), `builtin` (the built-in tables only), `none`, a collection directory with `collection.json`, one `.table.gz`, or an `http(s)` URL of a collection. A collection loads only the shards whose fingerprint filter the program hits at least three times; with a URL only those shards are downloaded (and kept in the cache). The built-in tables are core-js and the Babel, swc, tslib and regenerator-runtime helpers; a binary built with `--no-default-features` leaves core-js to the collection. |
| `--library-imports` | Opt-in, needs `-o`: an unpacked CommonJS module that is a whole, unpatched file of a library package (an exact whole-module match against a collection's complete-module rows) is handed to npm, and `package.json` pins the versions; run `npm install` in the output directory before running it. A module at `node_modules/PKG/FILE` is not written (npm installs the file there); one elsewhere becomes `module.exports = require("PKG/FILE")`, which fails loudly until the install. A module is replaced only when all its requires go to replaced modules of its own package, it reads no bundler state and no wrapper `arguments`, and one version fits every replaced module of its package; nothing is replaced unless every module under `node_modules/` is, since npm install removes or overwrites the rest. Complete rows come only from shards that mark them checked (the package file names nothing a bundler substitutes, such as `process.env.NODE_ENV`, and node resolves the specifier to it), so older collections replace nothing. The JSON report lists `library_imports {replaced, kept, pins}`. See [what Untwist guarantees](guarantees.md#options-outside-the-promise). |
| `--types[=jsdoc\|ts]` | Experimental, opt-in: annotate only types that hold for every value on every run, as JSDoc (the default) or TypeScript (see [Proven types](types.md)). |
| `--restore svelte` | Opt-in, needs `-o`: also write each compiled Svelte 5 component back as a `.svelte` file (see [Svelte restore](restore.md#svelte-restore)). |
| `--restore solid` | Opt-in, needs `-o`: also write each compiled SolidJS component back as a `.jsx` file (see [Solid restore](restore.md#solid-restore)). Both frameworks: `--restore svelte,solid`. |
| `--rename MODE` | `none` (default), `mangle`, `simple`, `smart` or `unique`. `-m` is short for `--rename mangle`. |
| `--no-deobfuscate`, `--no-unminify`, `--no-unpack`, `--no-jsx` | Skip a stage. |
| `--split-hoisted` | Also split Rollup/Vite scope-hoisted bundles, when the split provably keeps behaviour. |
| `--split-assume-modules` | With `--split-hoisted`: assume the split tree is ES modules for reading and for running in node, so `document.currentScript`, classic-script load timing and sloppy-mode top-level semantics are not preserved. Lifts the `currentScript` refusal, splits a bundle that sits inside an outer wrapper function, and makes every Rollup commonjs wrapper its own module while everything else stays in the entry. See [known divergences](known-divergences/unpack.md). |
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
| `--report text\|json` | Print what every stage and pass did. `-v` is short for `--report text`. The JSON form carries `schema_version`; [docs/report.md](report.md) has its schema and compatibility rules. |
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

## WebAssembly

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

## Rust library

```sh
cargo add untwist
```

```rust
use untwist::{Options, Pipeline};

let output = Pipeline::new(Options::default()).run("var a = !0;");
println!("{}", output.code());
output.write_to("out-dir")?;
```

## npm (WebAssembly)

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
[README](../crates/untwist-wasm/npm/README.md) for the full API and the flag format.
