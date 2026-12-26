import { LISTED_BUDGET_SHARE } from "./judge.mjs";

const LANE_NAMES = ["default", "unsafe"];
const NOT_JUDGED = "not-judged:";
const TOO_SLOW = "obfuscated-too-slow";
const OUTPUT_TOO_SLOW = `${NOT_JUDGED}output-too-slow`;
const HEADER =
  "# case lane reason: the sweep cases allowed to fail, the lanes allowed to be not judged (reason `not-judged:...`), and (lane `skip`) the cases allowed to be skipped; any other failure, unjudged lane or skip, a harness error, or a listed case that did not run fails the sweep. A skip listed as obfuscated-too-slow needs more than a third of the CPU budget, so it may run or not, and a lane listed as not-judged:output-too-slow may pass or not be judged. Rewrite with --write-expect.\n";

function lanesWith(rows, verdict) {
  return rows
    .filter((row) => row.verdict === "ran")
    .flatMap((row) => LANE_NAMES.filter((lane) => row.lanes[lane].verdict === verdict).map((lane) => ({ key: `${row.id} ${lane}`, reason: row.lanes[lane].reason })));
}

function unjudgedLanes(rows) {
  return lanesWith(rows, "not-judged").map(({ key, reason }) => ({ key, reason: `${NOT_JUDGED}${reason}` }));
}

function skipped(rows) {
  return rows.filter((row) => row.verdict === "skip").map((row) => ({ key: `${row.id} skip`, reason: row.reason }));
}

function nearBudget(rows, slowCpu) {
  return rows.filter((row) => row.verdict === "ran" && row.obfCpu > slowCpu * LISTED_BUDGET_SHARE).map((row) => ({ key: `${row.id} skip`, reason: TOO_SLOW }));
}

function readList(text) {
  const entries = text
    .split("\n")
    .map((line) => line.replace(/#.*/, "").trim())
    .filter(Boolean)
    .map((line) => line.split(/\s+/))
    .map(([id, lane, reason = ""]) => [`${id} ${lane}`, reason]);
  return new Map(entries);
}

export function expectText(rows, slowCpu) {
  const skips = skipped(rows).filter(({ reason }) => reason !== "harness-error");
  const lines = [...lanesWith(rows, "fail"), ...unjudgedLanes(rows), ...nearBudget(rows, slowCpu), ...skips].map(({ key, reason }) => `${key} ${reason ?? ""}`.trim()).sort();
  return HEADER + lines.map((line) => `${line}\n`).join("");
}

function missingCases({ listed, rows, planned, complete }) {
  const ranIds = new Set(rows.filter((row) => row.verdict === "ran").map((row) => row.id));
  const slowIds = new Set(skipped(rows).filter(({ key, reason }) => reason === TOO_SLOW && listed.get(key) === TOO_SLOW).map(({ key }) => key.split(" ")[0]));
  return [...listed.keys()].filter((key) => {
    const [id, lane] = key.split(" ");
    if (!planned.has(id)) return complete;
    return lane !== "skip" && !ranIds.has(id) && !slowIds.has(id);
  });
}

function laneChanges(listed, rows) {
  const isListedUnjudged = (key) => listed.get(key)?.startsWith(NOT_JUDGED) === true;
  const failing = lanesWith(rows, "fail");
  const unjudged = unjudgedLanes(rows);
  const open = new Set([...failing, ...unjudged].map(({ key }) => key));
  const passing = [...lanesWith(rows, "pass"), ...lanesWith(rows, "pass-kept")];
  return {
    failing,
    unjudged,
    unexpected: failing.filter(({ key }) => !listed.has(key) || isListedUnjudged(key)),
    newUnjudged: unjudged.filter(({ key }) => !isListedUnjudged(key)),
    fixed: passing.filter(({ key }) => listed.has(key) && !open.has(key) && listed.get(key) !== OUTPUT_TOO_SLOW),
    renamed: [...failing, ...unjudged].filter(({ key, reason }) => listed.has(key) && listed.get(key) !== reason),
  };
}

function skipChanges(listed, rows) {
  const skips = skipped(rows);
  const ranIds = rows.filter((row) => row.verdict === "ran").map((row) => `${row.id} skip`);
  return {
    skips,
    harness: skips.filter(({ reason }) => reason === "harness-error"),
    newSkips: skips.filter(({ key, reason }) => reason !== "harness-error" && !listed.has(key)),
    nowRuns: ranIds.filter((key) => listed.has(key) && listed.get(key) !== TOO_SLOW),
  };
}

export function compareExpect({ text, rows, planned, complete }) {
  const listed = readList(text);
  const lanes = laneChanges(listed, rows);
  const skips = skipChanges(listed, rows);
  const missing = missingCases({ listed, rows, planned, complete });
  const lines = [
    ...lanes.fixed.map(({ key }) => `now passes (remove from EXPECT): ${key}`),
    ...skips.nowRuns.map((key) => `now runs (remove from EXPECT): ${key}`),
    ...lanes.renamed.map(({ key, reason }) => `other reason than listed: ${key} ${reason}`),
    ...lanes.unexpected.map(({ key, reason }) => `REGRESSION: ${key} ${reason ?? ""}`),
    ...lanes.newUnjudged.map(({ key, reason }) => `NEW NOT JUDGED: ${key} ${reason.slice(NOT_JUDGED.length)}`),
    ...skips.newSkips.map(({ key, reason }) => `NEW SKIP: ${key} ${reason ?? ""}`),
    ...skips.harness.map(({ key }) => `HARNESS ERROR: ${key}`),
    ...missing.map((key) => `DID NOT RUN: ${key}`),
    `expect: ${lanes.failing.length} failing, ${lanes.unexpected.length} not listed, ${lanes.fixed.length} listed now pass; ${lanes.unjudged.length} not judged, ${lanes.newUnjudged.length} not listed; ${skips.skips.length} skipped, ${skips.newSkips.length} not listed, ${skips.harness.length} harness errors, ${skips.nowRuns.length} listed now run; ${missing.length} listed did not run`,
  ];
  const problems = [lanes.unexpected, lanes.newUnjudged, skips.newSkips, skips.harness, missing];
  return { ok: problems.every((list) => list.length === 0), lines };
}
