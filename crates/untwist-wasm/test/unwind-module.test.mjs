import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';

import { assertUnwinds, WASM_TARGET, wasmCargoArgs, wasmCargoEnv } from '../unwind.mjs';

const PROBE = fileURLToPath(new URL('unwind-probe', import.meta.url));

function builtProbe() {
  const target = mkdtempSync(join(tmpdir(), 'unwind-probe-'));
  try {
    execFileSync('cargo', [...wasmCargoArgs([], 'unwind-probe'), '--locked', '--target-dir', target], {
      cwd: PROBE,
      stdio: 'inherit',
      env: wasmCargoEnv(),
    });
    return readFileSync(join(target, WASM_TARGET, 'release/unwind_probe.wasm'));
  } finally {
    rmSync(target, { recursive: true, force: true });
  }
}

test('a module built with the recipe catches a panic, drops what it held and keeps running', async () => {
  const bytes = builtProbe();
  assertUnwinds(bytes, 'the probe');
  const { instance } = await WebAssembly.instantiate(bytes);
  const { doubled_or_payload: call, drops } = instance.exports;
  assert.equal(call(4), 8);
  assert.equal(call(12), 1012);
  assert.equal(drops(), 2);
  assert.equal(call(5), 10);
  assert.equal(call(30), 1030);
  assert.equal(drops(), 4);
});
