import assert from 'node:assert/strict';
import { existsSync, mkdtempSync, readFileSync, statSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { deflateRawSync, gzipSync } from 'node:zlib';

import {
  archiveName,
  checksumOf,
  ensure,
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
  const fetchImpl = async (url) => {
    hits.push(url);
    const body = routes[url];
    return body === undefined ? new Response('missing', { status: 404 }) : new Response(body);
  };
  return { fetchImpl, hits };
}

function release(binary, checksum) {
  const name = archiveName(TAG, LINUX);
  const archive = tarGz(memberName(TAG, LINUX), binary);
  const line = `${checksum ?? sha256(archive)}  ${name}\n`;
  return {
    name,
    archive,
    routes: {
      [`https://example.test/${TAG}/${name}`]: archive,
      [`https://example.test/${TAG}/${name}.sha256`]: line,
    },
  };
}

test('every published platform has a target and musl Linux has none', () => {
  assert.equal(targetFor('linux', 'x64', true), LINUX);
  assert.equal(targetFor('darwin', 'arm64', false), 'aarch64-apple-darwin');
  assert.equal(targetFor('win32', 'x64', false), WINDOWS);
  assert.equal(targetFor('linux', 'x64', false), null);
  assert.equal(targetFor('freebsd', 'x64', false), null);
  assert.equal(archiveName(TAG, WINDOWS), `untwist-${TAG}-${WINDOWS}.zip`);
  assert.equal(memberName(TAG, LINUX), `untwist-${TAG}-${LINUX}/untwist`);
});

test('a checksum line must name the archive it checks', () => {
  const hash = 'a'.repeat(64);
  assert.equal(checksumOf(`${hash}  x.tar.gz\n`, 'x.tar.gz'), hash);
  assert.equal(checksumOf(`${hash} *x.tar.gz`, 'x.tar.gz'), hash);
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
  const { name, routes } = release(Buffer.from('#!/bin/sh\n'));
  const { fetchImpl, hits } = server(routes);

  await assert.rejects(
    ensure({ tag: TAG, target: LINUX, cache, base: 'https://example.test', fetchImpl, checksums: { [name]: 'f'.repeat(64) } }),
    /nothing was installed/,
  );
  assert.ok(hits.every((url) => !url.endsWith('.sha256')), hits.join(', '));
});
