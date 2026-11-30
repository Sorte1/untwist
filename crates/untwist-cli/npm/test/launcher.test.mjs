import assert from 'node:assert/strict';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, statSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { deflateRawSync, gzipSync } from 'node:zlib';

import {
  archiveName,
  atLeast,
  checksumOf,
  download,
  ensure,
  locate,
  memberName,
  sha256,
  targetFor,
  untar,
  unzip,
} from '../lib/launcher.mjs';

const TAG = 'v9.0.0';
const LINUX = 'x86_64-unknown-linux-gnu';
const WINDOWS = 'x86_64-pc-windows-msvc';

function tarGz(name, contents) {
  const header = Buffer.alloc(512);
  header.write(name, 0, 'utf8');
  header.write('0000755\0', 100);
  header.write('0000000\0', 108);
  header.write('0000000\0', 116);
  header.write(`${contents.length.toString(8).padStart(11, '0')}\0`, 124);
  header.write('00000000000\0', 136);
  header.write('        ', 148);
  header.write('0', 156);
  header.write('ustar\0', 257);
  header.write('00', 263);
  const sum = header.reduce((total, byte) => total + byte, 0);
  header.write(`${sum.toString(8).padStart(6, '0')}\0 `, 148);
  const padded = Buffer.alloc(Math.ceil(contents.length / 512) * 512);
  contents.copy(padded);
  return gzipSync(Buffer.concat([header, padded, Buffer.alloc(1024)]));
}

function zipped(name, contents) {
  const data = deflateRawSync(contents);
  const nameBytes = Buffer.from(name);
  const local = Buffer.alloc(30);
  local.writeUInt32LE(0x04034b50, 0);
  local.writeUInt16LE(8, 8);
  local.writeUInt32LE(data.length, 18);
  local.writeUInt32LE(contents.length, 22);
  local.writeUInt16LE(nameBytes.length, 26);
  const central = Buffer.alloc(46);
  central.writeUInt32LE(0x02014b50, 0);
  central.writeUInt16LE(8, 10);
  central.writeUInt32LE(data.length, 20);
  central.writeUInt32LE(contents.length, 24);
  central.writeUInt16LE(nameBytes.length, 28);
  central.writeUInt32LE(0, 42);
  const centralStart = local.length + nameBytes.length + data.length;
  const end = Buffer.alloc(22);
  end.writeUInt32LE(0x06054b50, 0);
  end.writeUInt16LE(1, 8);
  end.writeUInt16LE(1, 10);
  end.writeUInt32LE(central.length + nameBytes.length, 12);
  end.writeUInt32LE(centralStart, 16);
  return Buffer.concat([local, nameBytes, data, central, nameBytes, end]);
}

function server(routes) {
  const hits = [];
  const signals = [];
  const fetchImpl = async (url, options) => {
    hits.push(url);
    signals.push(options?.signal);
    const body = routes[url];
    return body === undefined ? new Response('missing', { status: 404 }) : new Response(body);
  };
  return { fetchImpl, hits, signals };
}

function release(binary, checksum) {
  const name = archiveName(TAG, LINUX);
  const archive = tarGz(memberName(TAG, LINUX), binary);
  const line = `${checksum ?? sha256(archive)}  ${name}\n`;
  return {
    name,
    archive,
    pinned: { [name]: sha256(archive), [memberName(TAG, LINUX)]: sha256(binary) },
    routes: {
      [`https://example.test/${TAG}/${name}`]: archive,
      [`https://example.test/${TAG}/${name}.sha256`]: line,
    },
  };
}

test('every published platform has a target and musl Linux has none', () => {
  assert.equal(targetFor('linux', 'x64', '2.35'), LINUX);
  assert.equal(targetFor('linux', 'arm64', '2.34'), 'aarch64-unknown-linux-gnu');
  assert.equal(targetFor('darwin', 'arm64', null), 'aarch64-apple-darwin');
  assert.equal(targetFor('win32', 'x64', null), WINDOWS);
  assert.equal(targetFor('linux', 'x64', null), null);
  assert.equal(targetFor('freebsd', 'x64', null), null);
  assert.equal(archiveName(TAG, WINDOWS), `untwist-${TAG}-${WINDOWS}.zip`);
  assert.equal(memberName(TAG, LINUX), `untwist-${TAG}-${LINUX}/untwist`);
});

test('a Linux system below the glibc floor is told which version it has', () => {
  assert.throws(() => targetFor('linux', 'x64', '2.31'), /glibc 2\.34 or newer, but this system has glibc 2\.31/);
  assert.equal(atLeast('2.34', '2.34'), true);
  assert.equal(atLeast('2.40', '2.34'), true);
  assert.equal(atLeast('3.0', '2.34'), true);
  assert.equal(atLeast('2.4', '2.34'), false);
});

test('a checksum line must name the archive it checks', () => {
  const hash = 'a'.repeat(64);
  assert.equal(checksumOf(`${hash}  x.tar.gz\n`, 'x.tar.gz'), hash);
  assert.equal(checksumOf(`${hash} *x.tar.gz`, 'x.tar.gz'), hash);
  assert.equal(checksumOf(`${hash}  ./x.tar.gz\r\n`, 'x.tar.gz'), hash);
  assert.equal(checksumOf(`${hash.toUpperCase()}  x.tar.gz`, 'x.tar.gz'), hash);
  assert.throws(() => checksumOf(`\uFEFF${hash}  x.tar.gz`, 'x.tar.gz'));
  assert.throws(() => checksumOf(`${hash}  y.tar.gz`, 'x.tar.gz'));
  assert.throws(() => checksumOf('abc  x.tar.gz', 'x.tar.gz'));
});

test('the binary is taken from its exact path in a tar.gz or zip archive', () => {
  const member = memberName(TAG, LINUX);
  assert.deepEqual(untar(tarGz(member, Buffer.from('elf')), member), Buffer.from('elf'));
  assert.throws(() => untar(tarGz(member, Buffer.from('elf')), 'other'), /holds no other/);
  const exe = memberName(TAG, WINDOWS);
  assert.deepEqual(unzip(zipped(exe, Buffer.from('pe')), exe), Buffer.from('pe'));
  assert.throws(() => unzip(Buffer.from('not a zip at all, not at all'), exe), /not a zip/);
});

test('a release archive is checked, unpacked and cached', async () => {
  const cache = mkdtempSync(join(tmpdir(), 'untwist-mcp-'));
  const { routes } = release(Buffer.from('#!/bin/sh\n'));
  const { fetchImpl, hits } = server(routes);

  const binary = await ensure({ tag: TAG, target: LINUX, cache, base: 'https://example.test', fetchImpl });
  const again = await ensure({ tag: TAG, target: LINUX, cache, base: 'https://example.test', fetchImpl });

  assert.equal(binary, again);
  assert.equal(readFileSync(binary, 'utf8'), '#!/bin/sh\n');
  if (process.platform !== 'win32') assert.equal(statSync(binary).mode & 0o777, 0o755);
  assert.equal(hits.length, 2);
});

test('an archive that does not match its checksum is not installed', async () => {
  const cache = mkdtempSync(join(tmpdir(), 'untwist-mcp-'));
  const { routes } = release(Buffer.from('#!/bin/sh\n'), '0'.repeat(64));
  const { fetchImpl } = server(routes);

  await assert.rejects(
    ensure({ tag: TAG, target: LINUX, cache, base: 'https://example.test', fetchImpl }),
    /nothing was installed/,
  );
  assert.equal(existsSync(join(cache, TAG, LINUX, 'untwist')), false);
});

test('the checksums recorded in the package win over the release files', async () => {
  const cache = mkdtempSync(join(tmpdir(), 'untwist-mcp-'));
  const { name, routes, pinned } = release(Buffer.from('#!/bin/sh\n'));
  const { fetchImpl, hits } = server(routes);
  const checksums = { ...pinned, [name]: 'f'.repeat(64) };

  await assert.rejects(
    ensure({ tag: TAG, target: LINUX, cache, base: 'https://example.test', fetchImpl, checksums }),
    /nothing was installed/,
  );
  assert.ok(hits.every((url) => !url.endsWith('.sha256')), hits.join(', '));
});

test('a cached binary is checked on every start and replaced when it does not match', async () => {
  const cache = mkdtempSync(join(tmpdir(), 'untwist-mcp-'));
  const { routes, pinned } = release(Buffer.from('#!/bin/sh\n'));
  const { fetchImpl, hits } = server(routes);
  const options = { tag: TAG, target: LINUX, cache, base: 'https://example.test', fetchImpl, checksums: pinned };

  const binary = await ensure(options);
  const again = await ensure(options);
  writeFileSync(binary, 'planted');
  const restored = await ensure(options);

  assert.equal(binary, again);
  assert.equal(restored, binary);
  assert.equal(readFileSync(binary, 'utf8'), '#!/bin/sh\n');
  assert.equal(hits.length, 2);
});

test('an extracted binary that does not match the recorded hash is not installed', async () => {
  const cache = mkdtempSync(join(tmpdir(), 'untwist-mcp-'));
  const { routes, pinned } = release(Buffer.from('#!/bin/sh\n'));
  const { fetchImpl } = server(routes);
  const checksums = { ...pinned, [memberName(TAG, LINUX)]: 'e'.repeat(64) };

  await assert.rejects(
    ensure({ tag: TAG, target: LINUX, cache, base: 'https://example.test', fetchImpl, checksums }),
    /nothing was installed/,
  );
  assert.equal(existsSync(join(cache, TAG, LINUX, 'untwist')), false);
});

test('a package without a recorded hash for the binary refuses to run it', async () => {
  const cache = mkdtempSync(join(tmpdir(), 'untwist-mcp-'));
  const { name, routes, pinned } = release(Buffer.from('#!/bin/sh\n'));
  const { fetchImpl, hits } = server(routes);

  await assert.rejects(
    ensure({ tag: TAG, target: LINUX, cache, base: 'https://example.test', fetchImpl, checksums: { [name]: pinned[name] } }),
    /checksums\.json has no SHA-256 for/,
  );
  assert.equal(hits.length, 0);
});

test('a binary another launcher placed first is used when placing ours fails', async () => {
  const cache = mkdtempSync(join(tmpdir(), 'untwist-mcp-'));
  const { routes, pinned } = release(Buffer.from('#!/bin/sh\n'));
  const dir = join(cache, TAG, LINUX);
  const binary = join(dir, 'untwist');
  const { fetchImpl: serve } = server(routes);
  const raced = (placed) => async (url, options) => {
    const response = await serve(url, options);
    if (url.endsWith('.tar.gz')) {
      mkdirSync(dir, { recursive: true });
      writeFileSync(`${binary}.${process.pid}.partial`, 'busy');
      writeFileSync(binary, placed);
    }
    return response;
  };
  const options = { tag: TAG, target: LINUX, cache, base: 'https://example.test', checksums: pinned };

  await assert.rejects(ensure({ ...options, fetchImpl: raced('damaged') }), /EEXIST/);
  const placed = await ensure({ ...options, fetchImpl: raced('#!/bin/sh\n') });

  assert.equal(placed, binary);
  assert.equal(readFileSync(binary, 'utf8'), '#!/bin/sh\n');
});

test('downloads carry a time limit', async () => {
  const { fetchImpl, signals } = server({ 'https://example.test/x': 'body' });
  await download('https://example.test/x', 100, fetchImpl);
  assert.ok(signals[0] instanceof AbortSignal);
  const keepAlive = setTimeout(() => {}, 5000);
  const stalled = (url, { signal }) =>
    new Promise((_, reject) => signal.addEventListener('abort', () => reject(signal.reason)));
  await assert.rejects(download('https://example.test/stall', 100, stalled, 20), /timeout|aborted/i);
  clearTimeout(keepAlive);
});

test('without checksums.json the launcher refuses unless unpinned downloads are allowed', async () => {
  const env = { UNTWIST_MCP_CACHE: mkdtempSync(join(tmpdir(), 'untwist-mcp-')), UNTWIST_MCP_DOWNLOAD_BASE: 'http://127.0.0.1:9' };
  if (existsSync(new URL('../checksums.json', import.meta.url))) return;
  await assert.rejects(locate(env), /no checksums\.json.*UNTWIST_MCP_ALLOW_UNPINNED=1/);
});
