# Key order

V8 lists the keys of an object literal that starts with a spread in another order than the spec
when a plain key is repeated or is an accessor. `literals.mjs` holds that rule and the spec's.

- `node tools/key-order/run.mjs` compares the rule with the engine that runs it, on 3 x 60,000
  random literals. It also runs in Bun and Deno.
- `node tools/key-order/run.mjs --untwist <binary> --count 5000` compares the key order of the
  output with the input's. `--args=--unsafe` passes options on.
- `--helpers --args=--unsafe` does the same for random nested `__assign`, `__spreadValues` and
  `__spreadProps` calls, and compares the values too.
- `node tools/key-order/run.mjs --rows 400 > crates/untwist/tests/data/v8_key_order.tsv` writes
  the fixed set `repeated_key_order.rs` reads.

Checked 2026-12-26. The rule holds in V8 12.4 (node 22), 13.5 (Deno 2.3), 13.6 (node 24) and in
Chromium 156. Firefox 157 follows the spec. Bun 1.4 does too, except for some repeated accessors.
