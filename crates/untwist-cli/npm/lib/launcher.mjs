import { spawn } from 'node:child_process';
import { createHash } from 'node:crypto';
import { chmodSync, existsSync, mkdirSync, readFileSync, renameSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { gunzipSync, inflateRawSync } from 'node:zlib';

export const DOWNLOAD = 'https://github.com/Sorte1/untwist/releases/download';
const HERE = dirname(fileURLToPath(import.meta.url));
const PACKAGE = join(HERE, '..');
const MAX_ARCHIVE = 128 * 1024 * 1024;
const MAX_CHECKSUM = 4096;
const DOWNLOAD_TIMEOUT_MS = 300_000;
export const GLIBC_FLOOR = '2.34';
export const ALLOW_UNPINNED = 'UNTWIST_MCP_ALLOW_UNPINNED';

export const TARGETS = {
  'linux-x64': 'x86_64-unknown-linux-gnu',
  'linux-arm64': 'aarch64-unknown-linux-gnu',
  'darwin-x64': 'x86_64-apple-darwin',
  'darwin-arm64': 'aarch64-apple-darwin',
  'win32-x64': 'x86_64-pc-windows-msvc',
};

export function glibcVersion() {
  if (process.platform !== 'linux') return null;
  const report = process.report?.getReport?.();
  return report?.header?.glibcVersionRuntime || null;
}

export function atLeast(version, floor) {
  const parts = (text) => String(text).split('.').map((part) => Number.parseInt(part, 10) || 0);
  const have = parts(version);
  const need = parts(floor);
  for (let index = 0; index < Math.max(have.length, need.length); index += 1) {
    const difference = (have[index] ?? 0) - (need[index] ?? 0);
    if (difference !== 0) return difference > 0;
  }
  return true;
}

export function targetFor(platform, arch, glibc) {
  const target = TARGETS[`${platform}-${arch}`];
  if (!target) return null;
  if (platform !== 'linux') return target;
  if (!glibc) return null;
  if (!atLeast(glibc, GLIBC_FLOOR)) {
    throw new Error(
      `the untwist release builds for Linux need glibc ${GLIBC_FLOOR} or newer, but this system has glibc ${glibc}; install untwist with cargo and run \`untwist mcp\``,
    );
  }
  return target;
}

export function isWindows(target) {
  return target.includes('-windows-');
}

export function archiveName(tag, target) {
  return `untwist-${tag}-${target}.${isWindows(target) ? 'zip' : 'tar.gz'}`;
}

export function memberName(tag, target) {
  return `untwist-${tag}-${target}/${isWindows(target) ? 'untwist.exe' : 'untwist'}`;
}

export function checksumOf(text, name) {
  const line = text.split(/\r?\n/)[0] ?? '';
  const fields = line.split(/[ \t]+/).filter(Boolean);
  const hash = (fields[0] ?? '').toLowerCase();
  const named = fields[1]?.replace(/^\*/, '').replace(/^\.\//, '');
  if (!/^[0-9a-f]{64}$/.test(hash) || fields.length > 2 || (named !== undefined && named !== name)) {
    throw new Error(`${name}.sha256 is not a SHA-256 checksum line for ${name}`);
  }
  return hash;
}

export function sha256(bytes) {
  return createHash('sha256').update(bytes).digest('hex');
}

function cString(bytes) {
  const end = bytes.indexOf(0);
  return bytes.subarray(0, end === -1 ? bytes.length : end).toString('utf8');
}

export function untar(gzipped, member) {
  const tar = gunzipSync(gzipped, { maxOutputLength: MAX_ARCHIVE * 4 });
  let offset = 0;
  let longName = null;
  while (offset + 512 <= tar.length) {
    const header = tar.subarray(offset, offset + 512);
    if (header.every((byte) => byte === 0)) break;
    const size = parseInt(cString(header.subarray(124, 136)).trim() || '0', 8);
    const type = String.fromCharCode(header[156] || 48);
    const prefix = cString(header.subarray(345, 500));
    const base = cString(header.subarray(0, 100));
    const name = longName ?? (prefix ? `${prefix}/${base}` : base);
    const start = offset + 512;
    const body = tar.subarray(start, start + size);
    longName = null;
    if (type === 'L') {
      longName = cString(body);
    } else if (name === member) {
      if (type !== '0' && type !== '\0') throw new Error(`${member} in the archive is not a regular file`);
      return Buffer.from(body);
    }
    offset = start + Math.ceil(size / 512) * 512;
  }
  throw new Error(`the archive holds no ${member}`);
}

export function unzip(zip, member) {
  let end = -1;
  for (let at = zip.length - 22; at >= Math.max(0, zip.length - 65557); at -= 1) {
    if (zip.readUInt32LE(at) === 0x06054b50) {
      end = at;
      break;
    }
  }
  if (end === -1) throw new Error('the archive is not a zip file');
  const entries = zip.readUInt16LE(end + 10);
  let at = zip.readUInt32LE(end + 16);
  for (let index = 0; index < entries; index += 1) {
    if (zip.readUInt32LE(at) !== 0x02014b50) throw new Error('the zip central directory is damaged');
    const method = zip.readUInt16LE(at + 10);
    const compressed = zip.readUInt32LE(at + 20);
    const nameLength = zip.readUInt16LE(at + 28);
    const extraLength = zip.readUInt16LE(at + 30);
    const commentLength = zip.readUInt16LE(at + 32);
    const local = zip.readUInt32LE(at + 42);
    const name = zip.subarray(at + 46, at + 46 + nameLength).toString('utf8');
    at += 46 + nameLength + extraLength + commentLength;
    if (name !== member) continue;
    if (zip.readUInt32LE(local) !== 0x04034b50) throw new Error('the zip entry is damaged');
    const dataStart = local + 30 + zip.readUInt16LE(local + 26) + zip.readUInt16LE(local + 28);
    const data = zip.subarray(dataStart, dataStart + compressed);
    if (method === 0) return Buffer.from(data);
    if (method === 8) return inflateRawSync(data, { maxOutputLength: MAX_ARCHIVE * 4 });
    throw new Error(`${member} uses zip method ${method}`);
  }
  throw new Error(`the archive holds no ${member}`);
}

export async function download(url, limit, fetchImpl = fetch, timeoutMs = DOWNLOAD_TIMEOUT_MS) {
  const signal = AbortSignal.timeout(timeoutMs);
  const response = await fetchImpl(url, { redirect: 'follow', credentials: 'omit', signal });
  if (!response.ok) throw new Error(`${url}: http status ${response.status}`);
  const declared = Number(response.headers.get('content-length') ?? '0');
  if (declared > limit) throw new Error(`${url} is larger than ${limit} bytes`);
  const chunks = [];
  let total = 0;
  for await (const chunk of response.body) {
    if (signal.aborted) throw new Error(`${url}: no answer within ${timeoutMs / 1000} s`);
    total += chunk.length;
    if (total > limit) throw new Error(`${url} is larger than ${limit} bytes`);
    chunks.push(chunk);
  }
  return Buffer.concat(chunks);
}

export function cacheRoot(env = process.env, platform = process.platform) {
  if (env.UNTWIST_MCP_CACHE) return env.UNTWIST_MCP_CACHE;
  if (platform === 'win32' && env.LOCALAPPDATA) return join(env.LOCALAPPDATA, 'untwist-mcp');
  if (platform === 'darwin') return join(homedir(), 'Library', 'Caches', 'untwist-mcp');
  return join(env.XDG_CACHE_HOME || join(homedir(), '.cache'), 'untwist-mcp');
}

export function packaged() {
  const manifest = JSON.parse(readFileSync(join(PACKAGE, 'package.json'), 'utf8'));
  const file = join(PACKAGE, 'checksums.json');
  const checksums = existsSync(file) ? JSON.parse(readFileSync(file, 'utf8')) : null;
  return { tag: `v${manifest.version}`, checksums };
}

function pinnedHash(checksums, key) {
  const hash = checksums[key];
  if (!/^[0-9a-f]{64}$/.test(hash ?? '')) throw new Error(`checksums.json has no SHA-256 for ${key}`);
  return hash;
}

async function expectedHash({ base, tag, name, checksums, fetchImpl }) {
  if (checksums) return pinnedHash(checksums, name);
  const line = await download(`${base}/${tag}/${name}.sha256`, MAX_CHECKSUM, fetchImpl);
  return checksumOf(line.toString('utf8'), name);
}

function isIntact(binary, expected) {
  if (!existsSync(binary) || !statSync(binary).isFile()) return false;
  return expected === null || sha256(readFileSync(binary)) === expected;
}

export async function ensure({ tag, target, cache, base = DOWNLOAD, checksums = null, fetchImpl = fetch }) {
  const dir = join(cache, tag, target);
  const binary = join(dir, isWindows(target) ? 'untwist.exe' : 'untwist');
  const member = memberName(tag, target);
  const expectedBinary = checksums ? pinnedHash(checksums, member) : null;
  if (isIntact(binary, expectedBinary)) return binary;
  rmSync(binary, { force: true });
  const name = archiveName(tag, target);
  const expected = await expectedHash({ base, tag, name, checksums, fetchImpl });
  const archive = await download(`${base}/${tag}/${name}`, MAX_ARCHIVE, fetchImpl);
  const actual = sha256(archive);
  if (actual !== expected) {
    throw new Error(`the SHA-256 of ${name} is ${actual}, but ${expected} was expected; nothing was installed`);
  }
  const bytes = isWindows(target) ? unzip(archive, member) : untar(archive, member);
  if (expectedBinary !== null && sha256(bytes) !== expectedBinary) {
    throw new Error(`the SHA-256 of ${member} is ${sha256(bytes)}, but ${expectedBinary} was expected; nothing was installed`);
  }
  mkdirSync(dir, { recursive: true });
  const staged = `${binary}.${process.pid}.partial`;
  try {
    writeFileSync(staged, bytes, { mode: 0o755, flag: 'wx' });
    chmodSync(staged, 0o755);
    renameSync(staged, binary);
  } catch (error) {
    rmSync(staged, { force: true });
    if (isIntact(binary, expectedBinary)) return binary;
    throw error;
  }
  return binary;
}

export function unpinnedAllowed(env) {
  return env[ALLOW_UNPINNED] === '1';
}

export async function locate(env = process.env) {
  if (env.UNTWIST_MCP_BINARY) return env.UNTWIST_MCP_BINARY;
  const target = targetFor(process.platform, process.arch, glibcVersion());
  if (!target) {
    throw new Error(
      `no untwist release build for ${process.platform}-${process.arch}; install untwist with cargo and run \`untwist mcp\``,
    );
  }
  const { tag, checksums } = packaged();
  if (!checksums && !unpinnedAllowed(env)) {
    throw new Error(
      `this copy of untwist-mcp has no checksums.json, so it cannot check the binary it downloads; use the published package, or set ${ALLOW_UNPINNED}=1 to trust the .sha256 file of the release`,
    );
  }
  return ensure({
    tag,
    target,
    cache: cacheRoot(env),
    base: env.UNTWIST_MCP_DOWNLOAD_BASE || DOWNLOAD,
    checksums,
  });
}

export function run(binary, args) {
  const env = { ...process.env };
  if (env.UNTWIST_MCP_AUTO_UPDATE === undefined && !process.env.UNTWIST_MCP_BINARY) {
    env.UNTWIST_MCP_AUTO_UPDATE = '0';
  }
  const child = spawn(binary, ['mcp', ...args], { stdio: 'inherit', windowsHide: true, env });
  for (const signal of ['SIGINT', 'SIGTERM', 'SIGHUP']) {
    process.on(signal, () => child.kill(signal));
  }
  child.on('error', (error) => {
    process.stderr.write(`untwist-mcp: could not start ${binary}: ${error.message}\n`);
    process.exit(1);
  });
  child.on('exit', (code, signal) => {
    if (signal) {
      process.removeAllListeners(signal);
      process.kill(process.pid, signal);
      return;
    }
    process.exit(code ?? 1);
  });
}
