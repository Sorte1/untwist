import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { parseArgs } from "./common.mjs";
import { eligible, fillSnapshot } from "./npm.mjs";
import { pickVersions } from "./policy.mjs";

const HERE = dirname(fileURLToPath(import.meta.url));

const options = parseArgs(process.argv.slice(2), { top: "200", "max-versions": "4", "minor-versions": "8" });
if (!options.out) {
  console.error("usage: node select.mjs --out <dir> [--top 200] [--max-versions 4] [--minor-versions 8] [--wanted <file>] [--snapshot <file>] [--previous <selection.json>]");
  console.error("--previous: versions already in that selection keep the npm cutoff date they were first resolved at, so their cached tables stay valid");
  console.error("--wanted: every name in the file is sent to api.npmjs.org and registry.npmjs.org; give only public package names, never a list taken from a private bundle");
  console.error("--snapshot: the npm data is saved there as it comes in, and a rerun goes on from it");
  process.exit(2);
}
const overrides = JSON.parse(readFileSync(join(HERE, "overrides.json"), "utf8"));
const lines = (file) =>
  readFileSync(file, "utf8")
    .split("\n")
    .map((line) => line.replace(/#.*/, "").trim())
    .filter(Boolean);

const always = overrides.always ?? [];
const curated = new Set([...lines(join(HERE, "candidates.txt")), ...always]);
const found = existsSync(join(HERE, "candidates-npm.txt")) ? lines(join(HERE, "candidates-npm.txt")) : [];
const names = [...new Set([...curated, ...found, ...(options.wanted ? lines(options.wanted) : [])])];
const skip = new Set(overrides.skip ?? []);
const unbuildable = new Set(overrides.unbuildable ?? []);
const top = Number(options.top);
const limits = { major: Number(options["max-versions"]), minor: Number(options["minor-versions"]) };

mkdirSync(options.out, { recursive: true });
const snapshotFile = options.snapshot ?? join(options.out, "npm-snapshot.json");
const data = existsSync(snapshotFile)
  ? JSON.parse(readFileSync(snapshotFile, "utf8"))
  : { taken: new Date().toISOString().slice(0, 10), packages: {}, missing: [] };
data.missing ??= [];
const save = () => writeFileSync(snapshotFile, JSON.stringify(data, null, 1) + "\n");
await fillSnapshot(data, names, { curated, skip, top, always, save });

const chosen = [...new Set([...eligible(data, names, curated, skip).slice(0, top), ...always.filter((name) => data.packages[name]?.latest)])];
const previous = options.previous ? JSON.parse(readFileSync(options.previous, "utf8")) : null;
const previousCutoffs = new Map(
  (previous?.packages ?? []).flatMap((item) => item.versions.map((version) => [`${item.name}@${version}`, item.cutoffs?.[version] ?? previous.taken])),
);
function cutoffs(name, versions) {
  const kept = versions
    .map((version) => [version, previousCutoffs.get(`${name}@${version}`)])
    .filter(([, cutoff]) => cutoff && cutoff !== data.taken);
  return kept.length ? { cutoffs: Object.fromEntries(kept) } : {};
}
const selection = chosen
  .map((name, rank) => {
    const versions = pickVersions(data.packages[name], rank, limits, overrides.versions?.[name]).filter((version) => !unbuildable.has(`${name}@${version}`));
    return { name, downloads: data.packages[name].downloads, versions, ...cutoffs(name, versions) };
  })
  .filter((item) => item.versions.length > 0);
writeFileSync(join(options.out, "selection.json"), JSON.stringify({ taken: data.taken, packages: selection }, null, 1) + "\n");
console.error(`${selection.length} packages, ${selection.reduce((sum, item) => sum + item.versions.length, 0)} versions`);
