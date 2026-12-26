import { execFileSync } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { parseArgs } from "node:util";
import { compare, engineOrder, random, randomLiteral, specOrder, text, v8Order } from "./literals.mjs";

const { values } = parseArgs({
  options: {
    seeds: { type: "string", default: "3" },
    count: { type: "string", default: "60000" },
    untwist: { type: "string" },
    args: { type: "string", default: "" },
    rows: { type: "string" },
  },
});
const seeds = Array.from({ length: Number(values.seeds) }, (_, index) => index + 1);
const count = Number(values.count);

function literals(seed, amount) {
  const pick = random(seed);
  return Array.from({ length: amount }, () => randomLiteral(pick));
}

function checkEngine() {
  const tallies = seeds.map((seed) => compare(seed, count));
  tallies.forEach((tally, index) => console.log(`seed ${seeds[index]}`, JSON.stringify(tally)));
  return tallies.every((tally) => tally.engineIsV8Rule === count);
}

function rewritten(program, folder) {
  const file = join(folder, "literals.js");
  writeFileSync(file, program);
  const args = [...values.args.split(" ").filter(Boolean), file];
  return execFileSync(values.untwist, args, { encoding: "utf8", maxBuffer: 1 << 30, stdio: ["ignore", "pipe", "ignore"] });
}

function checkOutput(seed, folder) {
  const inputs = literals(seed, count).map(text);
  const program = `globalThis.orders = [\n${inputs.map((literal) => `() => (${literal})`).join(",\n")}\n].map((make) => Reflect.ownKeys(make()).join());\n`;
  (0, eval)(rewritten(program, folder));
  const wrong = inputs.filter((literal, index) => engineOrder(literal) !== globalThis.orders[index]);
  console.log(`seed ${seed} output: ${count - wrong.length} of ${count} in the input's order`, ...wrong.slice(0, 3));
  return globalThis.orders.length === count && wrong.length === 0;
}

function checkOutputs() {
  const folder = mkdtempSync(join(tmpdir(), "key-order-"));
  try {
    return seeds.map((seed) => checkOutput(seed, folder)).every(Boolean);
  } finally {
    rmSync(folder, { recursive: true });
  }
}

function fixedRows(amount) {
  const members = literals(1, count);
  const differing = members.filter((literal) => v8Order(literal) !== specOrder(literal));
  const computed = members.filter((literal) => literal[0]?.spread && literal.some((member) => member.computed));
  const chosen = new Set([...differing.slice(0, amount / 2), ...computed].map(text));
  return [...chosen].slice(0, amount).map((literal) => `${literal}\t${engineOrder(literal)}\n`).join("");
}

if (values.rows) {
  process.stdout.write(fixedRows(Number(values.rows)));
} else {
  process.exitCode = (values.untwist ? checkOutputs() : checkEngine()) ? 0 : 1;
}
