import assert from "node:assert/strict";
import { test } from "node:test";
import { compareExpect, expectText } from "../expect.mjs";

const PASS = { verdict: "pass" };
const FAIL = { verdict: "fail", reason: "machinery-left" };
const SLOW = { verdict: "not-judged", reason: "output-too-slow" };
const ENDLESS = { verdict: "not-judged", reason: "neither-ends" };
const ran = (id, lane) => ({ id, verdict: "ran", lanes: { default: lane, unsafe: PASS } });
const skip = (id, reason) => ({ id, verdict: "skip", reason });
const compare = (text, ...rows) => compareExpect({ text, rows, planned: new Set(rows.map((row) => row.id)), complete: true });

test("a lane that is not judged fails the run unless it is listed", () => {
  assert.equal(compare("", ran("a", ENDLESS)).ok, false);
  assert.match(compare("", ran("a", ENDLESS)).lines.join("\n"), /NEW NOT JUDGED: a default neither-ends/);
  assert.equal(compare("a default not-judged:neither-ends\n", ran("a", ENDLESS)).ok, true);
});

test("a listed failure does not excuse a lane that is not judged, nor the other way round", () => {
  assert.equal(compare("a default machinery-left\n", ran("a", ENDLESS)).ok, false);
  assert.equal(compare("a default not-judged:neither-ends\n", ran("a", FAIL)).ok, false);
  assert.equal(compare("a default machinery-left\n", ran("a", FAIL)).ok, true);
});

test("a listed lane that now passes is named and does not fail the run", () => {
  const { ok, lines } = compare("a default not-judged:neither-ends\nb default machinery-left\n", ran("a", PASS), ran("b", PASS));
  assert.equal(ok, true);
  assert.match(lines.join("\n"), /remove from EXPECT\): a default[^]*remove from EXPECT\): b default/);
});

test("a listed lane near the budget may pass, be not judged, or have its input skipped", () => {
  const text = "a default not-judged:output-too-slow\na skip obfuscated-too-slow\n";
  for (const row of [ran("a", SLOW), ran("a", PASS), skip("a", "obfuscated-too-slow")]) assert.equal(compare(text, row).ok, true, JSON.stringify(row));
  assert.doesNotMatch(compare(text, ran("a", PASS)).lines.join("\n"), /remove from EXPECT/);
  assert.equal(compare(text, ran("a", FAIL)).ok, false);
});

test("new skips, harness errors and listed cases that did not run fail the run", () => {
  assert.equal(compare("", skip("a", "too-big")).ok, false);
  assert.equal(compare("a skip too-big\n", skip("a", "too-big")).ok, true);
  assert.equal(compare("a skip harness-error\n", skip("a", "harness-error")).ok, false);
  assert.equal(compare("gone default machinery-left\n", ran("a", PASS)).ok, false);
});

test("the written list accepts the run it was written from", () => {
  const rows = [ran("a", FAIL), ran("b", ENDLESS), ran("c", SLOW), skip("d", "too-big"), { ...ran("e", PASS), obfCpu: 50 }];
  const text = expectText(rows, 60);
  assert.match(text, /^b default not-judged:neither-ends$/m);
  assert.match(text, /^e skip obfuscated-too-slow$/m);
  assert.equal(compare(text, ...rows).ok, true);
});
