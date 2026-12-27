# Building and testing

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
in [`fixtures/README.md`](../fixtures/README.md).

## Contributions

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in
this project by you, as defined in the Apache-2.0 license, shall be dual licensed as above,
without any additional terms or conditions.
