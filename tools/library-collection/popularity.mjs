import { existsSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { gunzipSync } from "node:zlib";
import { parseArgs } from "./common.mjs";
import { tableLabels } from "./labels.mjs";
import { downloadCounts } from "./npm.mjs";

const HERE = dirname(fileURLToPath(import.meta.url));
const OUT = join(HERE, "popularity.json");

const options = parseArgs(process.argv.slice(2));
if (!options.work) {
  console.error("usage: node popularity.mjs --work <dir>");
  console.error("Every package label in <dir>/tables that selection.json does not rank gets its last-month npm downloads in popularity.json; pack gives a shape that several packages hold to the most downloaded one.");
  process.exit(2);
}

const tables = join(options.work, "tables");
const labels = new Set();
for (const file of readdirSync(tables).filter((name) => name.endsWith(".table.gz"))) {
  for (const label of tableLabels(gunzipSync(readFileSync(join(tables, file))).toString("utf8"))) labels.add(label);
}
const selection = JSON.parse(readFileSync(join(options.work, "selection.json"), "utf8"));
const ranked = new Set(selection.packages.map((item) => item.name));
const known = existsSync(OUT) ? JSON.parse(readFileSync(OUT, "utf8")) : {};
const wanted = [...labels].filter((label) => !ranked.has(label) && !(label in known)).sort();
console.error(`${labels.size} labels, ${wanted.length} without downloads`);
const counts = { ...known, ...(await downloadCounts(wanted)) };
const kept = Object.fromEntries(Object.keys(counts).filter((name) => labels.has(name) && !ranked.has(name)).sort().map((name) => [name, counts[name]]));
writeFileSync(OUT, JSON.stringify(kept, null, 1) + "\n");
console.error(`${Object.keys(kept).length} packages in popularity.json`);
