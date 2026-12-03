const RANK = { perfect: 0, kept: 1, WRONG: 2 };

const count = (text) => (text === "-1" ? Infinity : Number(text));

export function laneOutcome(result) {
  return `${result.verdict}:${result.predicates}:${result.added}`;
}

function parse(text) {
  const [verdict, ...counts] = text.split(":");
  return { verdict, counts: counts.map(count) };
}

function ranked(outcome) {
  return outcome.verdict in RANK && outcome.counts.length === 2 && outcome.counts.every((value) => !Number.isNaN(value));
}

function residueChange(got, want) {
  return got.counts.some((value, index) => value > want.counts[index]) ? "worse" : "better";
}

export function change(gotText, wantText) {
  if (gotText === wantText) return "same";
  const got = parse(gotText);
  const want = parse(wantText);
  if (!ranked(got) || !ranked(want)) return "worse";
  if (got.verdict !== want.verdict) return RANK[got.verdict] < RANK[want.verdict] ? "better" : "worse";
  return residueChange(got, want);
}
