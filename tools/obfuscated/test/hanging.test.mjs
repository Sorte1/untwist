import assert from "node:assert/strict";
import { test } from "node:test";
import { isTooSlow, runUntilSettled, runWithCpuBudget } from "../hanging.mjs";

const WANTED = "one\ntwo\nthree\n";
const cutOff = (stdout) => ({ stdout, status: 124, timedOut: true });

function settle(first, { neverExits = true } = {}) {
  return runUntilSettled(() => first, () => ({ stdout: WANTED, status: 124, timedOut: true }), WANTED, neverExits);
}

test("a slow program that is still printing the source's output gets the long run", () => {
  assert.deepEqual(settle(cutOff("one\n")), { ...cutOff(WANTED), slow: true });
  assert.equal(settle(cutOff("")).slow, true);
});

test("a program that printed everything and keeps running is settled by the first run", () => {
  assert.equal(settle(cutOff(WANTED)).slow, false);
});

test("a program that should exit gets the long run when it printed everything but still runs", () => {
  assert.equal(settle(cutOff(WANTED), { neverExits: false }).slow, true);
});

test("a program that printed something else is settled by the first run", () => {
  assert.deepEqual(settle(cutOff("NaN\n")), { ...cutOff("NaN\n"), slow: false });
});

test("a program that ends by itself is settled by the first run", () => {
  assert.equal(settle({ stdout: "one\n", status: 1, timedOut: false }).slow, false);
});

const BUSY = "const used = () => { const { user, system } = process.cpuUsage(); return user + system; }; const busy = (ms) => { const end = used() + ms * 1000; while (used() < end); };";
const budgeted = (code, options = {}) =>
  runWithCpuBudget({ command: process.execPath, args: ["-e", `${BUSY}${code}`], cwd: process.cwd(), wanted: WANTED, neverExits: true, cpuSeconds: 5, graceSeconds: 1, wallSeconds: 60, ...options });

test("a program that prints late and then hangs is run to its last line", () => {
  const result = budgeted('console.log("one"); busy(700); console.log("two\\nthree"); setInterval(() => {}, 1000);');
  assert.equal(result.stdout, WANTED);
  assert.equal(result.timedOut, true);
  assert.ok(result.printedAt >= 0.7 && result.printedAt < 5, String(result.printedAt));
});

test("a program that exits after its last line is not reported as hanging", () => {
  const result = budgeted('console.log("one\\ntwo\\nthree");');
  assert.equal(result.stdout, WANTED);
  assert.equal(result.timedOut, false);
  assert.equal(result.status, 0);
});

test("output after the wanted text is seen", () => {
  const result = budgeted('console.log("one\\ntwo\\nthree"); setTimeout(() => console.log("four"), 200);');
  assert.equal(result.stdout, `${WANTED}four\n`);
});

test("a program that never prints the rest ends with its CPU budget", () => {
  const result = budgeted('console.log("one"); while (true);', { cpuSeconds: 1 });
  assert.equal(result.stdout, "one\n");
  assert.equal(result.timedOut, true);
});

test("a program that waits without using CPU ends at the wall limit", () => {
  const result = budgeted('console.log("one"); setInterval(() => {}, 1000);', { wallSeconds: 2 });
  assert.equal(result.stdout, "one\n");
  assert.equal(result.timedOut, true);
});

test("only a long run cut off in the middle of the wanted output is too slow", () => {
  const slow = { slow: true };
  assert.equal(isTooSlow({ ...cutOff("one\n"), ...slow }, WANTED, true), true);
  assert.equal(isTooSlow({ ...cutOff(WANTED), ...slow }, WANTED, true), false);
  assert.equal(isTooSlow({ ...cutOff("NaN\n"), ...slow }, WANTED, true), false);
  assert.equal(isTooSlow({ stdout: "one\n", status: 1, timedOut: false, ...slow }, WANTED, true), false);
});
