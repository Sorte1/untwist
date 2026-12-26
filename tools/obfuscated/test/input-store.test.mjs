import assert from "node:assert/strict";
import { mkdtempSync, readdirSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { inputKey, storedInput } from "../input-store.mjs";

const PARTS = { code: "console.log(1)", source: { stdout: "1\n", status: 0 }, node: "v24.0.0", host: ["host", "pinned", "watched"], heapMb: 96, timeout: 30, hangTimeout: 8, slowCpu: 60, hangs: false, silences: false, tool: "a" };
const newStore = () => mkdtempSync(join(tmpdir(), "sweep-inputs-"));

test("a stored input result is used again", () => {
  const dir = newStore();
  assert.deepEqual(storedInput(dir, PARTS, () => ({ run: 1 })), { run: 1 });
  assert.deepEqual(storedInput(dir, { ...PARTS }, () => assert.fail("ran again")), { run: 1 });
});

test("every part of the key makes a different result", () => {
  const changes = { code: "console.log(2)", source: { stdout: "2\n", status: 0 }, node: "v24.0.1", host: ["host", "pinned", "other"], heapMb: 97, timeout: 31, hangTimeout: 9, slowCpu: 61, hangs: true, silences: true, tool: "b" };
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
  storedInput(dir, PARTS, () => ({ run: 1 }));
  for (const name of readdirSync(dir)) writeFileSync(join(dir, name), "{");
  assert.deepEqual(storedInput(dir, PARTS, () => ({ run: 2 })), { run: 2 });
});

test("without a store every call runs", () => {
  assert.deepEqual(storedInput(null, PARTS, () => ({ run: 1 })), { run: 1 });
  assert.deepEqual(storedInput(null, PARTS, () => ({ run: 2 })), { run: 2 });
});
