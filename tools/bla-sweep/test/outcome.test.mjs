import assert from "node:assert/strict";
import { test } from "node:test";
import { change, laneOutcome } from "../outcome.mjs";

test("a lane outcome records the verdict and both residue counts", () => {
  assert.equal(laneOutcome({ verdict: "kept", predicates: 2, added: 330 }), "kept:2:330");
  assert.equal(laneOutcome({ verdict: "perfect", predicates: 0, added: 0 }), "perfect:0:0");
});

test("the same outcome is unchanged", () => {
  assert.equal(change("kept:2:330", "kept:2:330"), "same");
  assert.equal(change("refused", "refused"), "same");
});

test("a fall back from perfect to kept is worse", () => {
  assert.equal(change("kept:0:4", "perfect:0:0"), "worse");
});

test("a perfect decode of a kept case is better", () => {
  assert.equal(change("perfect:0:0", "kept:2:330"), "better");
});

test("more predicates or more added names left is worse", () => {
  assert.equal(change("kept:3:330", "kept:2:330"), "worse");
  assert.equal(change("kept:2:331", "kept:2:330"), "worse");
});

test("fewer left in one count and more in the other is worse", () => {
  assert.equal(change("kept:1:340", "kept:2:330"), "worse");
});

test("fewer left with no count growing is better", () => {
  assert.equal(change("kept:1:330", "kept:2:330"), "better");
  assert.equal(change("kept:2:12", "kept:2:330"), "better");
});

test("an output that no longer tokenizes is worse", () => {
  assert.equal(change("kept:2:-1", "kept:2:330"), "worse");
});

test("WRONG is worse than any recorded verdict", () => {
  assert.equal(change("WRONG:0:0", "kept:2:330"), "worse");
});

test("a verdict recorded without counts is worse than any change", () => {
  assert.equal(change("kept:0:0", "kept"), "worse");
  assert.equal(change("kept:2:330", "refused"), "worse");
  assert.equal(change("broken", "kept:2:330"), "worse");
});
