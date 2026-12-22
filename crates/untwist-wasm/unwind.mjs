export const WASM_TARGET = 'wasm32-unknown-unknown';
export const WASM_OPT_FEATURES = ['--enable-exception-handling'];

const UNWIND_RUSTFLAGS = ['-Cpanic=unwind', '-Ctarget-feature=+exception-handling', '-Cllvm-args=-wasm-use-legacy-eh'];
const HEADER_BYTES = 8;
const TAG_SECTION = 13;

export function wasmCargoArgs(features = [], crate = 'untwist-wasm') {
  return [
    '--config',
    `target.${WASM_TARGET}.rustflags=${JSON.stringify(UNWIND_RUSTFLAGS)}`,
    'build',
    '--release',
    '--target',
    WASM_TARGET,
    '-Zbuild-std=std,panic_unwind',
    '-p',
    crate,
    ...features,
  ];
}

export function wasmCargoEnv(env = process.env) {
  return { ...env, RUSTC_BOOTSTRAP: '1' };
}

function leb128(bytes, at) {
  let value = 0;
  let shift = 0;
  let offset = at;
  while (offset < bytes.length) {
    const byte = bytes[offset];
    offset += 1;
    value += (byte & 0x7f) * 2 ** shift;
    if ((byte & 0x80) === 0) {
      return { value, next: offset };
    }
    shift += 7;
  }
  return null;
}

export function sectionIds(bytes) {
  const ids = [];
  let offset = HEADER_BYTES;
  while (offset < bytes.length) {
    const size = leb128(bytes, offset + 1);
    if (size === null) {
      return ids;
    }
    ids.push(bytes[offset]);
    offset = size.next + size.value;
  }
  return ids;
}

export function unwinds(bytes) {
  return sectionIds(bytes).includes(TAG_SECTION);
}

export function assertUnwinds(bytes, path) {
  if (!unwinds(bytes)) {
    throw new Error(`${path} has no exception tag, so a panic would trap instead of unwinding`);
  }
}
