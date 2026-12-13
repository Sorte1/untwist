import { execFileSync } from 'node:child_process';
import { copyFileSync, existsSync, readFileSync, renameSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

import { assertUnwinds, WASM_OPT_FEATURES, WASM_TARGET, wasmCargoArgs, wasmCargoEnv } from '../unwind.mjs';

const HERE = dirname(fileURLToPath(import.meta.url));
const REPO = resolve(HERE, '../../..');
const OUTPUTS = ['untwist_wasm.js', 'untwist_wasm.d.ts', 'untwist_wasm_bg.wasm', 'untwist_wasm_bg.wasm.d.ts'];
const LICENSES = ['LICENSE-MIT', 'LICENSE-APACHE'];

function run(command, args, env = process.env) {
  console.log(`${command} ${args.join(' ')}`);
  execFileSync(command, args, { cwd: REPO, stdio: 'inherit', env });
}

function build() {
  const target = resolve(process.env.CARGO_TARGET_DIR ?? join(REPO, 'target'));
  run('cargo', wasmCargoArgs(), wasmCargoEnv());
  run('wasm-bindgen', ['--target', 'web', '--out-dir', HERE, join(target, WASM_TARGET, 'release/untwist_wasm.wasm')]);
  const module = join(HERE, 'untwist_wasm_bg.wasm');
  run('wasm-opt', ['-O2', ...WASM_OPT_FEATURES, module, '-o', `${module}.opt`]);
  renameSync(`${module}.opt`, module);
  assertUnwinds(readFileSync(module), module);
}

function copyLicenses() {
  for (const file of LICENSES) {
    copyFileSync(join(REPO, file), join(HERE, file));
  }
}

function check() {
  const missing = [...OUTPUTS, ...LICENSES].filter((file) => !existsSync(join(HERE, file)));
  if (missing.length > 0) {
    console.error(`missing ${missing.join(', ')}; run npm run build first`);
    process.exit(1);
  }
}

if (process.argv.includes('--check')) {
  copyLicenses();
  check();
} else {
  build();
  copyLicenses();
  check();
}
