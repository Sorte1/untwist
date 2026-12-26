import assert from "node:assert/strict";
import { mkdtempSync, readdirSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { inputKey, storedInput } from "../input-store.mjs";

const PARTS = { code: "console.log(1)", source: { stdout: "1\n", status: 0 }, node: "v24.0.0", host: ["host", "pinned", "watched"], heapMb: 96, timeout: 30, hangTimeout: 8, slowCpu: 60, hangs: false, silences: false, tool: "a", batch: "one" };
const RUN = { stdout: "1\n", stderr: "", status: 0, timedOut: false };
const resultOf = (stdout) => ({ obf: { ...RUN, stdout }, pinned: null, isConsoleUntouched: false });
const newStore = () => mkdtempSync(join(tmpdir(), "sweep-inputs-"));

test("a stored input result is used again", () => {
  const dir = newStore();
  assert.deepEqual(storedInput(dir, PARTS, () => resultOf("1")), resultOf("1"));
  assert.deepEqual(storedInput(dir, { ...PARTS }, () => assert.fail("ran again")), resultOf("1"));
});

test("every part of the key makes a different result", () => {
  const changes = { code: "console.log(2)", source: { stdout: "2\n", status: 0 }, node: "v24.0.1", host: ["host", "pinned", "other"], heapMb: 97, timeout: 31, hangTimeout: 9, slowCpu: 61, hangs: true, silences: true, tool: "b", batch: "two" };
  assert.deepEqual(Object.keys(changes).sort(), Object.keys(PARTS).sort());
  const keys = Object.entries(changes).map(([name, value]) => inputKey({ ...PARTS, [name]: value }));
  assert.equal(new Set([inputKey(PARTS), ...keys]).size, keys.length + 1);
});

test("a missing part is refused", () => {
  const { node, ...rest } = PARTS;
  assert.throws(() => inputKey(rest), /node/);
});

test("a damaged entry is run again", () => {
  const dir = newStore();
  storedInput(dir, PARTS, () => resultOf("1"));
  for (const name of readdirSync(dir)) writeFileSync(join(dir, name), "{");
  assert.deepEqual(storedInput(dir, PARTS, () => resultOf("2")), resultOf("2"));
});

test("an entry of another shape is run again", () => {
  const good = resultOf("1");
  const shapes = [null, {}, [], "x", 0, false, { obf: RUN }, { ...good, obf: null }, { ...good, obf: { ...RUN, timedOut: undefined } }, { ...good, pinned: {} }, { ...good, isConsoleUntouched: "no" }];
  for (const shape of shapes) {
    const dir = newStore();
    storedInput(dir, PARTS, () => good);
    for (const name of readdirSync(dir)) writeFileSync(join(dir, name), JSON.stringify(shape));
    assert.deepEqual(storedInput(dir, PARTS, () => resultOf("2")), resultOf("2"), JSON.stringify(shape));
  }
});

test("without a store every call runs", () => {
  assert.deepEqual(storedInput(null, PARTS, () => resultOf("1")), resultOf("1"));
  assert.deepEqual(storedInput(null, PARTS, () => resultOf("2")), resultOf("2"));
});
