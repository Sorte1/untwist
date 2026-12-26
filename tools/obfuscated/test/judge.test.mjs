import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { HOST_PRELOAD, PINNED_CONSOLE } from "../hosts.mjs";
import { compareSilenced, judge, laneFacts, tally } from "../judge.mjs";

const SOURCE = { stdout: "right\n", stderr: "", status: 0, timedOut: false };
const SILENT = { ...SOURCE, stdout: "" };
const HEAP = { stdout: "", stderr: "FATAL ERROR: Reached heap limit", status: null, timedOut: false };
const CUT = { stdout: "", stderr: "", status: 124, timedOut: true };
const PRINTED_THEN_CUT = { ...CUT, stdout: "right\n" };
const WRONG = { ...SOURCE, stdout: "wrong\n" };
const BUDGET = 60;

const silenced = (change) => compareSilenced({ source: SOURCE, hangs: false, input: HEAP, pinnedInput: SOURCE, output: SILENT, pinnedOutput: SOURCE, ...change });

function verdictOf(lane, { source = SOURCE, hangs = false, input = SOURCE, pinnedInput = null, inputCpu, output, pinnedOutput = SOURCE, leftover = false, notes = [] }) {
  const expect = { source, hangs, obf: input, pinned: pinnedInput, silences: pinnedInput !== null, inputCpu };
  const facts = laneFacts({ lane, printed: output, expect, slowCpu: BUDGET, runPinned: () => pinnedOutput });
  const { verdict, reason } = judge({ lane, notes, leftover, timedOut: output.timedOut, ...facts });
  return [verdict, reason];
}

test("a silenced output passes when input and output print the source text with the console read-only", () => {
  assert.equal(silenced({}), "same");
  assert.deepEqual(verdictOf("default", { input: HEAP, pinnedInput: SOURCE, output: SILENT }), ["pass", undefined]);
});

test("a silenced output that prints something else with the console read-only fails", () => {
  assert.equal(silenced({ pinnedOutput: WRONG }), "output-differs");
  assert.deepEqual(verdictOf("default", { input: HEAP, pinnedInput: SOURCE, output: SILENT, pinnedOutput: WRONG }), ["fail", "output-differs"]);
});

test("a wrong output is a failure even when neither program ends", () => {
  assert.equal(silenced({ hangs: true, pinnedInput: PRINTED_THEN_CUT, output: CUT, pinnedOutput: WRONG }), "output-differs");
});

test("an output that ends wrongly with the console read-only fails", () => {
  assert.equal(silenced({ pinnedOutput: { ...SOURCE, status: 1 } }), "output-differs");
  assert.equal(silenced({ pinnedOutput: PRINTED_THEN_CUT }), "output-differs");
});

test("two programs that both never end are not judged", () => {
  const both = { hangs: true, input: HEAP, pinnedInput: PRINTED_THEN_CUT, output: CUT, pinnedOutput: PRINTED_THEN_CUT };
  assert.equal(silenced(both), "neither-ends");
  assert.deepEqual(verdictOf("default", both), ["not-judged", "neither-ends"]);
});

test("the output is not blamed when the input does not print the source text with the console read-only", () => {
  assert.equal(silenced({ pinnedInput: WRONG, pinnedOutput: WRONG }), "input-differs");
  assert.deepEqual(verdictOf("default", { input: HEAP, pinnedInput: WRONG, output: SILENT, pinnedOutput: WRONG }), ["not-judged", "input-differs"]);
});

test("an output that never ends where the silenced input ends fails", () => {
  assert.equal(silenced({ input: SILENT, output: HEAP }), "output-differs");
  assert.deepEqual(verdictOf("default", { input: SILENT, pinnedInput: SOURCE, output: CUT }), ["fail", "output-hangs"]);
});

test("an output that exits normally where the silenced input throws fails", () => {
  assert.equal(silenced({ input: { ...SILENT, status: 1 } }), "output-differs");
});

test("an output that prints where the silenced input is silent fails", () => {
  assert.equal(silenced({ output: SOURCE }), "output-differs");
  assert.deepEqual(verdictOf("default", { input: HEAP, pinnedInput: SOURCE, output: WRONG }), ["fail", "output-differs"]);
});

test("an output cut off by the CPU budget is not judged only when its input needs much of the budget", () => {
  const cut = { ...CUT, slow: true };
  assert.deepEqual(verdictOf("default", { inputCpu: 57, output: cut }), ["not-judged", "output-too-slow"]);
  assert.deepEqual(verdictOf("default", { inputCpu: 2, output: cut }), ["fail", "output-hangs"]);
  assert.deepEqual(verdictOf("default", { output: cut }), ["fail", "output-hangs"]);
  assert.deepEqual(verdictOf("default", { inputCpu: 57, output: { ...cut, stdout: "wro" } }), ["fail", "output-hangs"]);
  assert.deepEqual(verdictOf("default", { inputCpu: 57, output: { ...cut, slow: false } }), ["fail", "output-hangs"]);
  assert.deepEqual(verdictOf("unsafe", { inputCpu: 57, output: cut }), ["fail", "output-hangs"]);
});

test("a read-only run cut off by the CPU budget does not hide a wrong normal run", () => {
  const cut = { input: HEAP, pinnedInput: SOURCE, inputCpu: 57, pinnedOutput: { ...CUT, stdout: "ri", slow: true } };
  assert.deepEqual(verdictOf("default", { ...cut, output: SILENT }), ["not-judged", "output-too-slow"]);
  assert.deepEqual(verdictOf("default", { ...cut, output: WRONG }), ["fail", "output-differs"]);
  assert.deepEqual(verdictOf("default", { ...cut, output: { ...SILENT, status: 1 } }), ["fail", "output-differs"]);
});

test("an output as silent as its input fails when it prints something else with the console read-only", () => {
  const silent = { input: SILENT, pinnedInput: SOURCE, output: SILENT };
  assert.deepEqual(verdictOf("default", silent), ["pass", undefined]);
  assert.deepEqual(verdictOf("default", { ...silent, pinnedOutput: WRONG }), ["fail", "silenced-output-differs"]);
  assert.deepEqual(verdictOf("default", { ...silent, pinnedOutput: SILENT }), ["fail", "silenced-output-differs"]);
  assert.deepEqual(verdictOf("default", { ...silent, pinnedOutput: { ...SOURCE, status: 1 } }), ["fail", "silenced-output-differs"]);
  assert.deepEqual(verdictOf("default", { ...silent, pinnedInput: WRONG, pinnedOutput: WRONG }), ["not-judged", "input-differs"]);
});

test("a silent output that hangs like its input is checked with the console read-only", () => {
  const hanging = { hangs: true, input: CUT, pinnedInput: PRINTED_THEN_CUT, output: CUT, pinnedOutput: PRINTED_THEN_CUT };
  assert.deepEqual(verdictOf("default", hanging), ["pass", undefined]);
  assert.deepEqual(verdictOf("default", { ...hanging, pinnedOutput: { ...CUT, stdout: "wrong\n" } }), ["fail", "silenced-output-differs"]);
});

test("a silent output whose read-only run is cut off is not judged only near the CPU budget", () => {
  const cut = { input: SILENT, pinnedInput: SOURCE, output: SILENT, pinnedOutput: { ...CUT, stdout: "ri", slow: true } };
  assert.deepEqual(verdictOf("default", { ...cut, inputCpu: 57 }), ["not-judged", "output-too-slow"]);
  assert.deepEqual(verdictOf("default", { ...cut, inputCpu: 2 }), ["fail", "silenced-output-differs"]);
});

test("an output that prints the source text needs no read-only run", () => {
  const expect = { source: SOURCE, hangs: false, obf: SILENT, pinned: SOURCE, silences: true };
  const facts = laneFacts({ lane: "default", printed: SOURCE, expect, slowCpu: BUDGET, runPinned: () => assert.fail("ran") });
  assert.equal(facts.sameAsSource, true);
});

test("a silenced unsafe output that exits is named after the console protection it kept", () => {
  const kept = { hangs: true, input: CUT, pinnedInput: PRINTED_THEN_CUT, output: SILENT, leftover: true };
  assert.deepEqual(verdictOf("unsafe", kept), ["fail", "console-disable-left"]);
  assert.deepEqual(verdictOf("unsafe", { ...kept, pinnedOutput: WRONG }), ["fail", "output-differs"]);
});

test("an unsafe output that hangs like its input is named after the machinery it kept", () => {
  const hanging = { hangs: true, input: PRINTED_THEN_CUT, output: PRINTED_THEN_CUT, leftover: true };
  assert.deepEqual(verdictOf("unsafe", hanging), ["fail", "machinery-left"]);
  assert.deepEqual(verdictOf("unsafe", { ...hanging, leftover: false }), ["fail", "output-hangs"]);
  assert.deepEqual(verdictOf("unsafe", { ...hanging, output: CUT }), ["fail", "output-hangs"]);
  assert.deepEqual(verdictOf("unsafe", { ...hanging, hangs: false, input: SOURCE }), ["fail", "output-hangs"]);
});

test("machinery left without a premise note still fails", () => {
  assert.deepEqual(verdictOf("default", { output: SOURCE, leftover: true, notes: ["remove-decoder-machinery: decoder machinery kept: 1 reference(s)"] }), ["fail", "machinery-left-without-premise"]);
});

test("lanes that were not judged are counted apart from passes and failures", () => {
  const lanes = [{ verdict: "pass" }, { verdict: "pass-kept" }, { verdict: "fail", reason: "output-differs" }, { verdict: "not-judged", reason: "neither-ends" }];
  assert.deepEqual(tally(lanes), { cases: 4, pass: 1, kept: 1, fail: 1, notJudged: 1, notJudgedReasons: { "neither-ends": 1 }, rate: "50.0%" });
});

const SILENCE = "console.log = () => {};";

function runWith(preload, code) {
  const dir = mkdtempSync(join(tmpdir(), "sweep-judge-"));
  writeFileSync(join(dir, "host.cjs"), preload);
  writeFileSync(join(dir, "program.js"), code);
  const { stdout, stderr, status } = spawnSync(process.execPath, ["--require", join(dir, "host.cjs"), join(dir, "program.js")], { encoding: "utf8" });
  return { stdout, stderr, status, timedOut: false };
}

test("a wrong string behind a disabled console is found by running it", () => {
  const input = `${SILENCE} console.log("right");`;
  const output = `${SILENCE} console.log("wrong");`;
  const compare = (code) =>
    compareSilenced({ source: SOURCE, hangs: false, input: HEAP, pinnedInput: runWith(HOST_PRELOAD + PINNED_CONSOLE, input), output: runWith(HOST_PRELOAD, code), pinnedOutput: runWith(HOST_PRELOAD + PINNED_CONSOLE, code) });
  assert.equal(compare(output), "output-differs");
  assert.equal(compare(input), "same");
});
