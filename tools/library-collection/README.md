# Library collection

`cargo xtask library-collection` builds the library collection that `untwist --libraries` and the playground load. The package list is `selection.json`. The bundlers and minifiers are pinned in `package.json` / `package-lock.json`, and the build matrix (bundler x minifier) is `matrix.json`. Besides the bundlers' own output, three lanes lower the package code the way older-browser builds do: `esbuild-babel-es5` and `esbuild-swc-es5` run every package file through Babel (`@babel/preset-env`, IE 11) or swc (`es5`) before esbuild bundles it, as `babel-loader` and `swc-loader` do, and `vite8-es2015` is Vite with `build.target: "es2015"` (oxc lowering).

Names come from the bundle's source map. A binding name declared in several files of one package version (React's CommonJS builds repeat the client's function names in `profiling` and the server builds) is credited to the first of those files; a name declared in two packages, or outside the installed packages, is left out. A function a transpiler named after its object key (`createApp: function createApp() {...}`) counts only when no declaration has that name. Subpath exports that point only at types, CSS or JSON, and the `server`, `node`, `profiling`, `test` and `cli` subpaths, are not bundled.

## Per-version cache

Published npm versions never change, so each package-version is built once and kept as a cache entry: the untwist observations of every build of that version, in both lanes. An entry is stored as `entries/<key>.gz`, where the key is the SHA-256 of:

- the package name and version, and the tarball integrity from the npm registry (checked against the installed `package-lock.json`);
- the npm cutoff date the dependencies were resolved at (`taken` in `selection.json`, or the version's own date in `cutoffs`);
- `SHAPE_EPOCH`;
- the SHA-256 of `package-lock.json` (the bundlers and minifiers);
- the generator: the SHA-256 of `install.mjs`, `build.mjs`, `common.mjs`, `browser.mjs`, `sources.mjs` and the xtask code that turns a build into rows;
- the SHA-256 of `matrix.json`.

Each entry also holds those inputs, and an entry whose inputs do not hash to its file name is rebuilt. `build` builds only the versions with no entry, then makes every package table from the entries. `pack` is unchanged, so the collection is byte-identical whether the entries were built now or came from the cache.

The untwist binary is not part of the key: `SHAPE_EPOCH` stands for untwist's output on library code. When a change alters that output, bump `SHAPE_EPOCH` (the canary test in `fixtures/library-collection/canary` catches it), and the next build starts a new cache.

## Selection

`select.mjs` ranks the candidates by last-month npm downloads and writes `selection.json`. The candidates are `candidates.txt` (hand-picked, kept unless `@types` or deprecated), `candidates-npm.txt` (found among the most downloaded and most depended-on npm packages) and `--wanted <file>`. A found package needs a browser signal (a `browser` field, a `module` field, or a `browser` or `module` export condition) and must not be build tooling, a CLI, a type-only package or node only (native addons, `os`/`cpu` fields, node-only dependencies such as `ws` without a `browser` map); `policy.mjs` holds these rules. `overrides.json` skips packages, leaves out versions whose install fails (`unbuildable`, so the release does not retry them every run) and always adds the known bundle libraries (three, jquery, moment, pixi.js, phaser, ...).

Versions follow the per-version downloads of the last week: the versions that cover 80% of them, the latest version, and the latest patch of every minor (top 100, `--minor-versions`, default 8) or every major (the rest, `--max-versions`, default 4) with at least 2% of the downloads.

A shape that several packages hold (a package that bundles a copy of another one, such as `ms` inside `engine.io-client` or `react-reconciler` inside `@react-three/fiber`) stays only with the most downloaded holder; a shape in 8 or more packages is dropped. A small package does not take the rows of a larger one it shares most of its code with unless it is also downloaded at least as much. `overrides.json` `drop_labels` lists labels whose rows are left out (`@vue/compiler-sfc` bundles copies of buffer, postcss and source-map that would otherwise carry its name; `oauth` is a node-only dependency whose `lib/sha1.js` is a copy of Paul Johnston's SHA-1 that unrelated code also carries). `pack` reads the downloads from `selection.json` and, for packages that only come in as dependencies, from `popularity.json`. After a build that adds packages, `node popularity.mjs --work <work>` fills `popularity.json` for the dependency labels it lacks.

To grow the collection, run `select.mjs --out <dir> --top <n> --previous selection.json`. With `--previous`, versions already in the old selection keep their cutoff date, so their entries stay valid when the snapshot is taken again.

## Filters

`pack` writes one filter file, `shards/<sha256>.prints`, that `untwist` and the playground load before any shard. For every shard it holds the `(loose, exact)` keys of its rows as sorted fingerprints of `ceil(log2(rows)) + 16` bits, Rice-coded (about 18.5 bits a row, 3.6 MB for the 2,000-package collection). A shard is fetched only when its package has at least three distinct fingerprint hits, one of them from a unit of 60 or more tokens, or a hit on the whole program: the cluster rule the matcher applies, so no shard that could give a name is left out. `collection.json` carries no string keys; the filters replace them.

## Build locally

Nothing built here is executed. `install.mjs` installs with `--ignore-scripts` into `<work>/pkgs`, and the bundlers only read the package code.

```sh
cd tools/library-collection && npm ci --ignore-scripts --no-audit --no-fund && cd ../..
cargo build --release --locked -p untwist-cli -p xtask
work=~/.cache/untwist-tmp/library-work
cache=~/.cache/untwist-tmp/library-cache
tag=library-cache-e$(target/release/xtask library-collection epoch)
mkdir -p "$work" && cp tools/library-collection/selection.json "$work/"
tools/library-collection/cache.sh pull "$cache" "$tag"
target/release/xtask library-collection build --work "$work" --cache "$cache" --untwist target/release/untwist --jobs 24
target/release/xtask library-collection pack --work "$work" --out "$work/collection"
```

`build` deletes a version's install and bundles once its entry is written (`--keep-builds` keeps them). The cache defaults to `<work>/cache`.

## Share new entries

```sh
tools/library-collection/cache.sh push "$cache" "$tag"
```

`push` packs the entries the shared cache lacks into `batch-<sha256>.tar` (with a `SHA256SUMS` of its entries) and uploads it to the `library-cache-e<epoch>` prerelease with `gh`, creating the prerelease if needed. `pull` downloads each batch it has not seen, checks the batch SHA-256 against its name, allows only `SHA256SUMS` and `entries/<sha256>.gz` in the tar, checks every entry against `SHA256SUMS`, and never overwrites an entry it already has.

The release workflow pulls the cache, builds only the missing versions, and a separate job with write access uploads the new batch. Entries for an old epoch or an old generator stay in their release unused; delete the release to start it again.
