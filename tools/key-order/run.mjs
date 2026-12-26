import { execFileSync } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { parseArgs } from "node:util";
import { compare, engineOrder, random, randomLiteral, specOrder, text, v8Order } from "./literals.mjs";
import { HELPERS, helperCall, SHOW } from "./helpers.mjs";

const { values } = parseArgs({
  options: {
    seeds: { type: "string", default: "3" },
    count: { type: "string", default: "60000" },
    untwist: { type: "string" },
    args: { type: "string", default: "" },
    rows: { type: "string" },
    helpers: { type: "boolean", default: false },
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

function programOf(inputs) {
  const makers = inputs.map((input) => `(S, Q) => show(${values.helpers ? input : `(${input})`})`);
  return `"use strict";${values.helpers ? HELPERS : ""}${SHOW}globalThis.orders = [\n${makers.join(",\n")}\n].map((make) => { try { return make({ b: 1, d: 2 }, { a: 3, c: 4 }); } catch (error) { return error.name; } });\n`;
}

function inputsOf(seed) {
  const pick = random(seed);
  return Array.from({ length: count }, () => (values.helpers ? helperCall(pick, 3) : text(randomLiteral(pick))));
}

function ordersOf(program) {
  (0, eval)(`(function () {${program}}).call(undefined)`);
  return globalThis.orders;
}

function checkOutput(seed, folder) {
  const inputs = inputsOf(seed);
  const program = programOf(inputs);
  const expected = ordersOf(program);
  const output = rewritten(program, folder);
  const actual = ordersOf(output);
  const wrong = inputs.filter((_, index) => expected[index] !== actual[index]);
  const left = output.match(/__(assign|spreadValues|spreadProps)\(/g)?.length ?? 0;
  const calls = program.match(/__(assign|spreadValues|spreadProps)\(/g)?.length ?? 0;
  console.log(`seed ${seed} output: ${count - wrong.length} of ${count} as the input, helper calls ${calls} -> ${left}`, ...wrong.slice(0, 3));
  return actual.length === count && wrong.length === 0;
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
