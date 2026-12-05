import { readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { checksumOf, sha256, TARGETS, archiveName, memberName, isWindows, untar, unzip } from '../lib/launcher.mjs';

const [dir, tag, out] = process.argv.slice(2);
if (!dir || !tag || !out) {
  console.error('usage: node scripts/checksums.mjs <dir with the archives> <tag> <checksums.json>');
  process.exit(2);
}
const present = new Set(readdirSync(dir));
const checksums = {};
for (const target of Object.values(TARGETS)) {
  const name = archiveName(tag, target);
  if (!present.has(name) || !present.has(`${name}.sha256`)) {
    console.error(`missing ${name} or its .sha256 in ${dir}`);
    process.exit(1);
  }
  const expected = checksumOf(readFileSync(join(dir, `${name}.sha256`), 'utf8'), name);
  const actual = sha256(readFileSync(join(dir, name)));
  if (actual !== expected) {
    console.error(`${name}: SHA-256 ${actual} does not match its .sha256 file (${expected})`);
    process.exit(1);
  }
  checksums[name] = expected;
  const member = memberName(tag, target);
  const archive = readFileSync(join(dir, name));
  checksums[member] = sha256(isWindows(target) ? unzip(archive, member) : untar(archive, member));
}
writeFileSync(out, `${JSON.stringify(checksums, null, 2)}\n`);
console.log(`wrote ${Object.keys(checksums).length} checksums (archives and binaries) to ${out}`);
