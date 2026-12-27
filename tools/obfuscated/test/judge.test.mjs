import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { HOST_PRELOAD, PINNED_CONSOLE } from "../hosts.mjs";
import { assessPatiently, compareSilenced, judge, laneFacts, needsSlowLimit, stderrDiffers, tally } from "../judge.mjs";

const SOURCE = { stdout: "right\n", stderr: "", status: 0, timedOut: false };
const SILENT = { ...SOURCE, stdout: "" };
const HEAP = { stdout: "", stderr: "FATAL ERROR: Reached heap limit", status: null, timedOut: false };
const CUT = { stdout: "", stderr: "", status: 124, timedOut: true };
const PRINTED_THEN_CUT = { ...CUT, stdout: "right\n" };
const WRONG = { ...SOURCE, stdout: "wrong\n" };
const BUDGET = 60;

const silenced = (change) => compareSilenced({ source: SOURCE, hangs: false, input: HEAP, pinnedInput: SOURCE, output: SILENT, pinnedOutput: SOURCE, ...change });

function verdictOf(lane, { source = SOURCE, hangs = false, input = SOURCE, pinnedInput = null, inputCpu, output, pinnedOutput = SOURCE, leftover = false, notes = [], runBudget = BUDGET }) {
  const expect = { source, hangs, obf: input, pinned: pinnedInput, inputCpu };
  const facts = laneFacts({ lane, printed: output, expect, slowCpu: BUDGET, runBudget, runPinned: () => pinnedOutput });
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
  assert.deepEqual(verdictOf("default", { inputCpu: 57, output: { ...cut, stdout: "wro" } }), ["fail", "output-differs"]);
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
  const expect = { source: SOURCE, hangs: false, obf: SILENT, pinned: SOURCE };
  const facts = laneFacts({ lane: "default", printed: SOURCE, expect, slowCpu: BUDGET, runBudget: BUDGET, runPinned: () => assert.fail("ran") });
  assert.equal(facts.sameAsSource, true);
});

test("a cut normal run fails at once only when the read-only run was quick, and else after the rerun", () => {
  const cut = { input: SILENT, pinnedInput: SOURCE, inputCpu: 57, output: { ...CUT, slow: true } };
  assert.deepEqual(verdictOf("default", { ...cut, pinnedOutput: SOURCE }), ["fail", "output-hangs"]);
  assert.deepEqual(verdictOf("default", { ...cut, pinnedOutput: { ...SOURCE, slow: true, printedAt: 20 } }), ["not-judged", "output-too-slow"]);
  assert.deepEqual(verdictOf("default", { ...cut, runBudget: 3 * BUDGET, pinnedOutput: { ...SOURCE, slow: true, printedAt: 20 } }), ["fail", "output-hangs"]);
  assert.deepEqual(verdictOf("default", { ...cut, runBudget: 3 * BUDGET, pinnedOutput: { ...SOURCE, slow: true, printedAt: 100 } }), ["not-judged", "output-too-slow"]);
  assert.deepEqual(verdictOf("default", { ...cut, pinnedOutput: { ...SOURCE, slow: true, printedAt: 50 } }), ["not-judged", "output-too-slow"]);
  assert.deepEqual(verdictOf("default", { ...cut, pinnedOutput: { ...CUT, stdout: "ri", slow: true } }), ["not-judged", "output-too-slow"]);
});

test("a cut normal run fails when the read-only run is complete but wrong", () => {
  const cut = { input: SILENT, pinnedInput: SOURCE, inputCpu: 57, output: { ...CUT, slow: true } };
  assert.equal(verdictOf("default", { ...cut, pinnedOutput: { ...WRONG, slow: true, printedAt: 50 } })[0], "fail");
  assert.equal(verdictOf("default", { ...cut, pinnedOutput: WRONG })[0], "fail");
});

test("an output stopped for printing wrong text is not called hanging", () => {
  assert.deepEqual(verdictOf("default", { output: { ...CUT, stdout: "wrong\n" } }), ["fail", "output-differs"]);
  assert.deepEqual(verdictOf("unsafe", { output: { ...CUT, stdout: "right\nmore\n" } }), ["fail", "output-differs"]);
  assert.deepEqual(verdictOf("default", { output: { ...CUT, stdout: "ri" } }), ["fail", "output-hangs"]);
});

test("a lane near a limit is run once more with larger limits before it is not judged", () => {
  const config = { slowCpu: 60, timeout: 30, hangTimeout: 8 };
  const seen = [];
  const assess = (answers) => (limits, reason) => {
    seen.push([limits, reason]);
    return { facts: answers[seen.length - 1] };
  };
  const settled = assessPatiently(assess([{ tooSlow: true }, { tooSlow: false, sameAsSource: true }]), config);
  assert.deepEqual(settled, { facts: { tooSlow: false, sameAsSource: true }, retried: "output-too-slow" });
  assert.equal(seen.length, 2);
  assert.deepEqual(seen[0], [config, undefined]);
  assert.ok(["slowCpu", "timeout", "hangTimeout"].every((name) => seen[1][0][name] > config[name]));
  seen.length = 0;
  assert.equal(assessPatiently(assess([{ silenced: "neither-ends" }, { silenced: "neither-ends" }]), config).retried, "neither-ends");
  seen.length = 0;
  assert.deepEqual(assessPatiently(assess([{ silenced: "output-differs" }]), config), { facts: { silenced: "output-differs" } });
  assert.equal(seen.length, 1);
});

test("text on stderr is compared only between programs that exit", () => {
  assert.equal(stderrDiffers(SOURCE, { ...SOURCE, stderr: "\n" }), false);
  assert.equal(stderrDiffers(SOURCE, { ...SOURCE, stderr: "warned" }), true);
  assert.equal(stderrDiffers(HEAP, SOURCE), null);
  assert.equal(stderrDiffers(null, SOURCE), null);
});

test("a silenced unsafe output is named after the console protection it kept", () => {
  const kept = { input: SILENT, pinnedInput: SOURCE, output: SILENT, leftover: true };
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

test("machinery left without a premise note fails even when the run cannot be judged", () => {
  const cut = { inputCpu: 57, output: { ...CUT, slow: true }, leftover: true };
  assert.deepEqual(verdictOf("default", cut), ["fail", "machinery-left-without-premise"]);
  assert.deepEqual(verdictOf("default", { ...cut, notes: ["pipeline: kept, code from text"] }), ["not-judged", "output-too-slow"]);
});

test("lanes that were not judged are counted apart from passes and failures", () => {
  const lanes = [{ verdict: "pass" }, { verdict: "pass-kept" }, { verdict: "fail", reason: "output-differs" }, { verdict: "not-judged", reason: "neither-ends" }];
  assert.deepEqual(tally(lanes), { cases: 4, pass: 1, kept: 1, fail: 1, notJudged: 1, notJudgedReasons: { "neither-ends": 1 }, passedInRerun: 0, rate: "50.0%" });
});

test("lanes that passed only in the rerun are counted", () => {
  const retried = "output-too-slow";
  const lanes = [{ verdict: "pass", retried }, { verdict: "pass-kept", retried }, { verdict: "pass" }, { verdict: "fail", retried }, { verdict: "not-judged", reason: retried, retried }];
  assert.equal(tally(lanes).passedInRerun, 2);
});

test("an unsafe lane gets the slow limit only where a hanging input needed it", () => {
  const needs = (lane, hangs, reference) => needsSlowLimit({ lane, hangs, reference });
  assert.equal(needs("unsafe", true, { slow: true }), true);
  assert.equal(needs("unsafe", true, { slow: false }), false);
  assert.equal(needs("unsafe", false, { slow: true }), false);
  assert.equal(needs("unsafe", true, null), false);
  assert.equal(needs("default", true, { slow: true }), true);
  assert.equal(needs("default", false, { slow: true }), true);
  assert.equal(needs("default", true, { slow: false }), false);
});

test("an undecoded unsafe output of a hanging input fails under either limit", () => {
  const lane = { hangs: true, input: { ...CUT, slow: true }, pinnedInput: PRINTED_THEN_CUT, output: CUT, leftover: true };
  assert.deepEqual(verdictOf("unsafe", { ...lane, pinnedOutput: CUT }), ["fail", "output-hangs"]);
  assert.deepEqual(verdictOf("unsafe", { ...lane, pinnedOutput: PRINTED_THEN_CUT }), ["fail", "console-disable-left"]);
  assert.deepEqual(verdictOf("unsafe", { ...lane, pinnedInput: null, output: PRINTED_THEN_CUT }), ["fail", "machinery-left"]);
});

test("an unsafe output that prints less than its hanging input keeps its own failure", () => {
  const source = { ...SOURCE, stdout: "one\ntwo\n" };
  const whole = { ...CUT, stdout: source.stdout, slow: true };
  const part = { ...CUT, stdout: "one\n", slow: true };
  const hidden = { source, hangs: true, input: { ...CUT, slow: true }, pinnedInput: whole, output: CUT, leftover: true };
  assert.deepEqual(verdictOf("unsafe", { ...hidden, pinnedOutput: part }), ["fail", "output-hangs"]);
  assert.deepEqual(verdictOf("unsafe", { source, hangs: true, input: whole, output: part, leftover: true }), ["fail", "output-hangs"]);
});

test("console-disable-left needs an input that was silenced", () => {
  const part = { ...CUT, stdout: "ri" };
  const loud = { hangs: true, input: PRINTED_THEN_CUT, pinnedInput: PRINTED_THEN_CUT, pinnedOutput: PRINTED_THEN_CUT, leftover: true };
  assert.deepEqual(verdictOf("unsafe", { ...loud, output: part }), ["fail", "output-hangs"]);
  assert.deepEqual(verdictOf("unsafe", { ...loud, output: PRINTED_THEN_CUT }), ["fail", "machinery-left"]);
  assert.deepEqual(verdictOf("unsafe", { ...loud, hangs: false, input: SOURCE, pinnedInput: SOURCE, output: SILENT, pinnedOutput: SOURCE }), ["fail", "output-differs"]);
  assert.deepEqual(verdictOf("unsafe", { ...loud, input: CUT, output: CUT }), ["fail", "console-disable-left"]);
});

test("console-disable-left needs a normal run that prints and ends like the silenced input", () => {
  const source = { ...SOURCE, stdout: "one\ntwo\nthree\n" };
  const one = { ...SOURCE, stdout: "one\n" };
  const named = (output) => verdictOf("unsafe", { source, input: one, pinnedInput: source, pinnedOutput: source, output, leftover: true })[1];
  assert.equal(named(one), "console-disable-left");
  assert.equal(named({ ...one, stdout: "one\ntwo\n" }), "output-differs");
  assert.equal(named({ ...one, stdout: `${source.stdout}four\n` }), "output-differs");
  assert.equal(named(SILENT), "output-differs");
  assert.equal(named(WRONG), "output-differs");
  assert.equal(named({ ...one, status: 1 }), "output-differs");
  assert.equal(named({ ...one, status: 124, timedOut: true }), "output-hangs");
});

test("console-disable-left needs the ending of a silenced input that never ends", () => {
  const never = { hangs: true, pinnedInput: PRINTED_THEN_CUT, pinnedOutput: PRINTED_THEN_CUT, leftover: true };
  const named = (input, output) => verdictOf("unsafe", { ...never, input, output })[1];
  assert.equal(named(CUT, CUT), "console-disable-left");
  assert.equal(named(HEAP, HEAP), "console-disable-left");
  assert.equal(named(HEAP, CUT), "output-hangs");
  assert.equal(named(CUT, HEAP), "output-differs");
  assert.equal(named(CUT, SILENT), "output-differs");
  assert.equal(named(CUT, PRINTED_THEN_CUT), "machinery-left");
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
