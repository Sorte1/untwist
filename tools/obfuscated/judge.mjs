import { isTooSlow } from "./hanging.mjs";

const PREMISE_NOTE = /^(inline-decoded-strings|remove-decoder-machinery|inline-decoder-wrappers|self-defending|debug-protection|console|domain-lock|pipeline): .*(global object|code from text|standard built-in|replace a built-in|patched|outside-code premise|would hang where the input runs|may still run)/;
const NEVER_ENDS = ["timeout", "heap-limit"];

const MOST_OF_BUDGET = 1 / 2;
const PATIENT_FACTOR = 3;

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

function needsLargerBudget(run, slowCpu, runBudget) {
  const isRerun = runBudget > slowCpu;
  return isRerun ? run.printedAt > runBudget * MOST_OF_BUDGET : run.slow === true;
}

function pinnedFacts({ printed, expect, isNearBudget, isCut, slowCpu, runBudget, runPinned }) {
  const { source, hangs, obf, pinned } = expect;
  const pinnedOutput = runPinned();
  const compareWith = (run) => compareSilenced({ source, hangs, input: obf, pinnedInput: pinned, output: printed, pinnedOutput: run });
  const isPinnedCut = isNearBudget && isTooSlow(pinnedOutput, source.stdout, hangs);
  const isNormalRunFine = isCut || compareWith(source) !== "output-differs";
  const isPinnedSlow = printsAndEnds(pinnedOutput, source, hangs) && needsLargerBudget(pinnedOutput, slowCpu, runBudget);
  return { silenced: compareWith(pinnedOutput), tooSlow: isPinnedCut ? isNormalRunFine : isCut && isPinnedSlow };
}

function defaultFacts({ printed, expect, slowCpu, runBudget, runPinned, printsSource, sameAsObf }) {
  if (printsSource || (sameAsObf && expect.pinned === null)) return { silenced: null, tooSlow: false };
  const isNearBudget = expect.inputCpu > slowCpu * LISTED_BUDGET_SHARE;
  const isCut = !sameAsObf && isNearBudget && isTooSlow(printed, expect.obf.stdout, expect.hangs);
  if (expect.pinned === null) return { silenced: null, tooSlow: isCut };
  return pinnedFacts({ printed, expect, isNearBudget, isCut, slowCpu, runBudget, runPinned });
}

export function laneFacts({ lane, printed, expect, slowCpu, runBudget, runPinned }) {
  const { source, obf, hangs, pinned } = expect;
  const sameAsSource = printed.stdout === source.stdout && endsLike(printed, source);
  const hangsLikeInput = hangs && printed.timedOut && printed.stdout === source.stdout;
  const runsLikeInput = printed.stdout === obf.stdout && ending(printed) === ending(obf);
  const sameAsObf = hangsLikeInput || runsLikeInput;
  const isInputSilenced = pinned !== null && obf.stdout !== source.stdout;
  const isRightSoFar = [source, obf].some((run) => run.stdout.startsWith(printed.stdout));
  const facts = { sameAsSource, sameAsObf, hangsLikeInput, isRightSoFar, consoleSilenced: false, silenced: null, tooSlow: false };
  if (lane === "unsafe") return { ...facts, consoleSilenced: isInputSilenced && runsLikeInput && printsAndEnds(runPinned(), source, hangs) };
  return { ...facts, ...defaultFacts({ printed, expect, slowCpu, runBudget, runPinned, printsSource: sameAsSource || hangsLikeInput, sameAsObf }) };
}

export function needsSlowLimit({ lane, hangs, reference }) {
  return reference?.slow === true && (lane === "default" || hangs);
}

function undecidedReason({ tooSlow, silenced }) {
  if (tooSlow) return "output-too-slow";
  return silenced === "neither-ends" ? silenced : undefined;
}

function patientLimits(config) {
  const slowCpu = config.slowCpu * PATIENT_FACTOR;
  return { ...config, slowCpu, timeout: config.slowCpu, hangTimeout: config.slowCpu };
}

export function assessPatiently(assess, config) {
  const first = assess(config);
  const reason = undecidedReason(first.facts);
  return reason ? { ...assess(patientLimits(config), reason), retried: reason } : first;
}

export function stderrDiffers(input, output) {
  if (!input || !output || [input, output].some((run) => run.timedOut || run.status !== 0)) return null;
  return input.stderr.trim() !== output.stderr.trim();
}

function differs(out) {
  return out.timedOut && out.isRightSoFar !== false ? "output-hangs" : "output-differs";
}

function unsafeVerdict(out) {
  if (out.consoleSilenced) return ["fail", "console-disable-left"];
  if (out.hangsLikeInput && out.leftover) return ["fail", "machinery-left"];
  if (!out.sameAsSource) return ["fail", differs(out)];
  return out.leftover ? ["fail", "machinery-left"] : ["pass"];
}

function defaultVerdict(out, refusals) {
  const isUnexplained = out.leftover && refusals.length === 0;
  const unjudged = undecidedReason(out) ?? (out.silenced === "input-differs" ? out.silenced : undefined);
  if (unjudged) return isUnexplained ? ["fail", "machinery-left-without-premise"] : ["not-judged", unjudged];
  if (out.silenced === "output-differs" && out.sameAsObf) return ["fail", "silenced-output-differs"];
  if (!out.sameAsSource && !out.sameAsObf && out.silenced !== "same") return ["fail", differs(out)];
  if (isUnexplained) return ["fail", "machinery-left-without-premise"];
  return out.leftover ? ["pass-kept"] : ["pass"];
}

export function judge(out) {
  const refusals = out.notes.filter((note) => PREMISE_NOTE.test(note));
  const [verdict, reason] = out.lane === "unsafe" ? unsafeVerdict(out) : defaultVerdict(out, refusals);
  return { ...out, refusals, verdict, reason };
}

export function passedInRerun(lane) {
  return lane.retried !== undefined && ["pass", "pass-kept"].includes(lane.verdict);
}

export function tally(lanes) {
  const count = (verdict) => lanes.filter((lane) => lane.verdict === verdict).length;
  const [pass, kept, notJudged] = ["pass", "pass-kept", "not-judged"].map(count);
  const reasons = [...new Set(lanes.filter((lane) => lane.verdict === "not-judged").map((lane) => lane.reason))].sort();
  const notJudgedReasons = Object.fromEntries(reasons.map((reason) => [reason, lanes.filter((lane) => lane.verdict === "not-judged" && lane.reason === reason).length]));
  const rate = lanes.length === 0 ? "-" : `${((100 * (pass + kept)) / lanes.length).toFixed(1)}%`;
  return { cases: lanes.length, pass, kept, fail: lanes.length - pass - kept - notJudged, notJudged, notJudgedReasons, passedInRerun: lanes.filter(passedInRerun).length, rate };
}
