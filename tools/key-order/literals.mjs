const NAMES = ["a", "c", "d", "e", "q r", "1.5", "7", "__proto__"];
const KINDS = ["value", "function", "method", "get", "set"];

export function random(seed) {
  let state = seed >>> 0;
  return (limit) => {
    state = (state + 0x6d2b79f5) >>> 0;
    let mixed = Math.imul(state ^ (state >>> 15), state | 1);
    mixed ^= mixed + Math.imul(mixed ^ (mixed >>> 7), mixed | 61);
    return ((mixed ^ (mixed >>> 14)) >>> 0) % limit;
  };
}

function randomMember(pick, first) {
  if ((first && pick(3)) || pick(5) === 0) {
    return { spread: true, names: NAMES.slice(0, 4).filter(() => pick(4) === 0) };
  }
  return { name: NAMES[pick(NAMES.length)], kind: KINDS[pick(KINDS.length)], computed: pick(4) === 0 };
}

const setsPrototype = (member) =>
  member.name === "__proto__" && !member.computed && (member.kind === "value" || member.kind === "function");

export function randomLiteral(pick) {
  const members = Array.from({ length: 1 + pick(7) }, (_, index) => randomMember(pick, index === 0));
  const prototypes = members.filter(setsPrototype);
  return members.filter((member) => !setsPrototype(member) || member === prototypes[0]);
}

function keyText({ name, computed }) {
  const plain = /^[\w.]+$/.test(name) ? name : JSON.stringify(name);
  return computed ? `[${JSON.stringify(name)}]` : plain;
}

function memberText(member, index) {
  if (member.spread) {
    return `...{${member.names.map((name) => `${name}:0`)}}`;
  }
  const key = keyText(member);
  const texts = {
    value: `${key}:${index}`,
    function: `${key}:function(){}`,
    method: `${key}(){}`,
    get: `get ${key}(){return ${index}}`,
    set: `set ${key}(v){}`,
  };
  return texts[member.kind];
}

export const text = (members) => `{${members.map(memberText).join()}}`;

const isAccessor = ({ kind }) => kind === "get" || kind === "set";

function overridden(members) {
  const later = new Map();
  const dropped = new Set();
  for (const member of members.toReversed()) {
    if (member.spread || member.computed || setsPrototype(member)) {
      continue;
    }
    const next = later.get(member.name);
    if (next && isAccessor(next) && isAccessor(member) && next.kind !== member.kind) {
      continue;
    }
    if (next) {
      dropped.add(member);
    }
    if (!next || isAccessor(next)) {
      later.set(member.name, member);
    }
  }
  return dropped;
}

function listed(members) {
  const names = members.flatMap((member) =>
    member.spread ? member.names : setsPrototype(member) ? [] : [member.name],
  );
  const unique = [...new Set(names)];
  return [...unique.filter((name) => name === "7"), ...unique.filter((name) => name !== "7")].join();
}

export const specOrder = (members) => listed(members);

export function v8Order(members) {
  if (!members[0]?.spread) {
    return listed(members);
  }
  const dropped = overridden(members);
  const found = members.findIndex((member, index) => index > 0 && (member.spread || member.computed));
  const end = found < 0 ? members.length : found;
  const cloned = members.slice(1, end).filter((member) => !dropped.has(member));
  return listed([
    members[0],
    ...cloned.filter((member) => !isAccessor(member)),
    ...cloned.filter(isAccessor),
    ...members.slice(end),
  ]);
}

export const engineOrder = (literal) => Reflect.ownKeys(Function(`return ${literal}`)()).join();

export function compare(seed, count) {
  const pick = random(seed);
  const tally = { literals: count, engineIsV8Rule: 0, engineIsSpec: 0, rulesDiffer: 0, examples: [] };
  for (let index = 0; index < count; index += 1) {
    const members = randomLiteral(pick);
    const literal = text(members);
    const engine = engineOrder(literal);
    const v8 = v8Order(members);
    const spec = specOrder(members);
    tally.engineIsV8Rule += engine === v8;
    tally.engineIsSpec += engine === spec;
    tally.rulesDiffer += v8 !== spec;
    if (engine !== v8 && tally.examples.length < 3) {
      tally.examples.push(`${literal} engine ${engine} v8 rule ${v8} spec ${spec}`);
    }
  }
  return tally;
}
