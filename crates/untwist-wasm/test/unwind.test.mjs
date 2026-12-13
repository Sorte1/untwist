import assert from 'node:assert/strict';
import { test } from 'node:test';

import { sectionIds, unwinds, wasmCargoArgs, wasmCargoEnv } from '../unwind.mjs';

const HEADER = [0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00];
const TYPES = [0x01, 0x04, 0x01, 0x60, 0x00, 0x00];
const TAG = [0x0d, 0x03, 0x01, 0x00, 0x00];
const LONG_CUSTOM = [0x00, 0x81, 0x01, ...new Array(129).fill(0)];

function module(...sections) {
  return Uint8Array.from([...HEADER, ...sections.flat()]);
}

test('a module without a tag section does not unwind', () => {
  assert.equal(unwinds(module(TYPES)), false);
});

test('a module with a tag section unwinds', () => {
  assert.equal(unwinds(module(TYPES, TAG)), true);
});

test('section sizes are read as multi-byte leb128', () => {
  assert.deepEqual(sectionIds(module(LONG_CUSTOM, TAG)), [0, 13]);
});

test('a truncated section size stops the walk', () => {
  assert.deepEqual(sectionIds(Uint8Array.from([...HEADER, 0x0d, 0x80])), []);
});

test('the cargo build asks for unwinding panics with wasm exception handling', () => {
  const args = wasmCargoArgs(['--features', 'types']);
  assert.ok(args.includes('-Zbuild-std=std,panic_unwind'));
  assert.match(args[1], /-Cpanic=unwind/);
  assert.match(args[1], /\+exception-handling/);
  assert.match(args[1], /-wasm-use-legacy-eh/);
  assert.deepEqual(args.slice(-2), ['--features', 'types']);
  assert.equal(wasmCargoEnv({}).RUSTC_BOOTSTRAP, '1');
});
