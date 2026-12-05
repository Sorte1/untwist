import { existsSync, readFileSync, renameSync, writeFileSync } from "node:fs";

const REGISTRY = "https://registry.npmjs.org/";
const ABBREVIATED = "application/vnd.npm.install-v1+json";
const ATTEMPTS = 6;
const PARALLEL = 8;

const [, , selectionFile, outFile] = process.argv;
if (!selectionFile || !outFile) {
  console.error("usage: node integrity.mjs <selection.json> <integrity.json>");
  process.exit(2);
}

async function packument(name) {
  for (let attempt = 0; attempt < ATTEMPTS; attempt++) {
    const response = await fetch(REGISTRY + name.replace("/", "%2f"), { headers: { accept: ABBREVIATED, "user-agent": "untwist-library-collection" } });
    if (response.status === 404) return null;
    if (response.ok) return response.json();
    await new Promise((done) => setTimeout(done, 5000 * (attempt + 1)));
  }
  return null;
}

function integrityOf(dist) {
  if (typeof dist?.integrity === "string") return dist.integrity;
  if (typeof dist?.shasum === "string") return `sha1-${Buffer.from(dist.shasum, "hex").toString("base64")}`;
  return null;
}

const selection = JSON.parse(readFileSync(selectionFile, "utf8"));
const known = existsSync(outFile) ? JSON.parse(readFileSync(outFile, "utf8")) : {};
const wanted = selection.packages.filter((item) => item.versions.some((version) => !known[`${item.name}@${version}`]));
let next = 0;
const missing = [];
async function worker() {
  while (next < wanted.length) {
    const item = wanted[next++];
    const data = await packument(item.name);
    for (const version of item.versions) {
      const integrity = integrityOf(data?.versions?.[version]?.dist);
      if (integrity) known[`${item.name}@${version}`] = integrity;
      else missing.push(`${item.name}@${version}`);
    }
  }
}
await Promise.all(Array.from({ length: PARALLEL }, worker));
const sorted = Object.fromEntries(Object.entries(known).sort(([left], [right]) => (left < right ? -1 : 1)));
writeFileSync(`${outFile}.tmp`, JSON.stringify(sorted, null, 1) + "\n");
renameSync(`${outFile}.tmp`, outFile);
for (const item of missing) console.error(`${item}: no tarball integrity in the registry`);
console.error(`${Object.keys(sorted).length} tarball integrities, ${wanted.length} packages asked`);
