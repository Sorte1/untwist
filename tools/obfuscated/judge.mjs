import { isTooSlow } from "./hanging.mjs";

const PREMISE_NOTE = /^(inline-decoded-strings|remove-decoder-machinery|inline-decoder-wrappers|self-defending|debug-protection|console|domain-lock|pipeline): .*(global object|code from text|standard built-in|replace a built-in|patched|outside-code premise|would hang where the input runs|may still run)/;
const NEVER_ENDS = ["timeout", "heap-limit"];

export const LISTED_BUDGET_SHARE = 1 / 3;

export function ending(run) {
  if (run.timedOut) return "timeout";
  if (/heap limit|heap out of memory/.test(run.stderr)) return "heap-limit";
  return `exit ${run.status}`;
}

export function printsLike(run, source, hangs) {
  return run.stdout === source.stdout && (hangs ? run.timedOut : endsLike(run, source));
}

function endsLike(run, source) {
  return !run.timedOut && run.status === source.status;
}

function printsAndEnds(run, source, hangs) {
  return run.stdout === source.stdout && (endsLike(run, source) || (hangs && run.timedOut));
}

function neverEnds(run) {
  return NEVER_ENDS.includes(ending(run));
}

export function compareSilenced({ source, hangs, input, pinnedInput, output, pinnedOutput }) {
  if (!printsAndEnds(pinnedInput, source, hangs)) return "input-differs";
  if (!printsAndEnds(pinnedOutput, source, hangs) || output.stdout !== input.stdout) return "output-differs";
  if (ending(output) === ending(input)) return "same";
  if (!neverEnds(input)) return "output-differs";
  if (endsLike(output, source)) return "same";
  return neverEnds(output) ? "neither-ends" : "output-differs";
}

function pinnedFacts({ printed, expect, isNearBudget, isCut, runPinned }) {
  const { source, hangs, obf, pinned } = expect;
  const pinnedOutput = runPinned();
  const compareWith = (run) => compareSilenced({ source, hangs, input: obf, pinnedInput: pinned, output: printed, pinnedOutput: run });
  const isPinnedCut = isNearBudget && isTooSlow(pinnedOutput, source.stdout, hangs);
  const isNormalRunFine = isCut || compareWith(source) !== "output-differs";
  const isPinnedRight = printsAndEnds(pinnedOutput, source, hangs);
  return { silenced: compareWith(pinnedOutput), tooSlow: isPinnedCut ? isNormalRunFine : isCut && isPinnedRight };
}

function defaultFacts({ printed, expect, slowCpu, runPinned, printsSource, sameAsObf }) {
  if (printsSource || (sameAsObf && expect.pinned === null)) return { silenced: null, tooSlow: false };
  const isNearBudget = expect.inputCpu > slowCpu * LISTED_BUDGET_SHARE;
  const isCut = !sameAsObf && isNearBudget && isTooSlow(printed, expect.obf.stdout, expect.hangs);
  if (expect.pinned === null) return { silenced: null, tooSlow: isCut };
  return pinnedFacts({ printed, expect, isNearBudget, isCut, runPinned });
}

export function laneFacts({ lane, printed, expect, slowCpu, runPinned }) {
  const { source, obf, hangs, silences } = expect;
  const sameAsSource = printed.stdout === source.stdout && endsLike(printed, source);
  const hangsLikeInput = hangs && printed.timedOut && printed.stdout === source.stdout;
  const sameAsObf = hangsLikeInput || (printed.stdout === obf.stdout && ending(printed) === ending(obf));
  const facts = { sameAsSource, sameAsObf, hangsLikeInput, consoleSilenced: false, silenced: null, tooSlow: false };
  if (lane === "unsafe") return { ...facts, consoleSilenced: !sameAsSource && silences && printsAndEnds(runPinned(), source, hangs) };
  return { ...facts, ...defaultFacts({ printed, expect, slowCpu, runPinned, printsSource: sameAsSource || hangsLikeInput, sameAsObf }) };
}

function unsafeVerdict(out) {
  const differs = out.timedOut ? "output-hangs" : "output-differs";
  if (out.consoleSilenced) return ["fail", "console-disable-left"];
  if (out.hangsLikeInput && out.leftover) return ["fail", "machinery-left"];
  if (!out.sameAsSource) return ["fail", differs];
  return out.leftover ? ["fail", "machinery-left"] : ["pass"];
}

function defaultVerdict(out, refusals) {
  if (out.tooSlow) return ["not-judged", "output-too-slow"];
  if (["neither-ends", "input-differs"].includes(out.silenced)) return ["not-judged", out.silenced];
  if (out.silenced === "output-differs" && out.sameAsObf) return ["fail", "silenced-output-differs"];
  if (!out.sameAsSource && !out.sameAsObf && out.silenced !== "same") return ["fail", out.timedOut ? "output-hangs" : "output-differs"];
  if (!out.leftover) return ["pass"];
  return refusals.length > 0 ? ["pass-kept"] : ["fail", "machinery-left-without-premise"];
}

export function judge(out) {
  const refusals = out.notes.filter((note) => PREMISE_NOTE.test(note));
  const [verdict, reason] = out.lane === "unsafe" ? unsafeVerdict(out) : defaultVerdict(out, refusals);
  return { ...out, refusals, verdict, reason };
}

export function tally(lanes) {
  const count = (verdict) => lanes.filter((lane) => lane.verdict === verdict).length;
  const [pass, kept, notJudged] = ["pass", "pass-kept", "not-judged"].map(count);
  const reasons = [...new Set(lanes.filter((lane) => lane.verdict === "not-judged").map((lane) => lane.reason))].sort();
  const notJudgedReasons = Object.fromEntries(reasons.map((reason) => [reason, lanes.filter((lane) => lane.verdict === "not-judged" && lane.reason === reason).length]));
  const rate = lanes.length === 0 ? "-" : `${((100 * (pass + kept)) / lanes.length).toFixed(1)}%`;
  return { cases: lanes.length, pass, kept, fail: lanes.length - pass - kept - notJudged, notJudged, notJudgedReasons, rate };
}
