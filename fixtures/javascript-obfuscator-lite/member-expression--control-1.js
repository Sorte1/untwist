function classify(value) {
  switch (typeof value) {
    case "number":
      if (value < 0) {
        return "negative";
      }
      return value % 2 === 0 ? "even" : "odd";
    case "string":
      return "text of " + value['\x6c\x65\x6e\x67\x74\x68'];
    case "boolean":
    case "undefined":
      return "flag";
    default:
      return "other";
  }
}
function parse(text) {
  try {
    if (text['\x6c\x65\x6e\x67\x74\x68'] === 0) {
      throw new Error("empty input");
    }
    return JSON['\x70\x61\x72\x73\x65'](text);
  } catch (error) {
    return "failed: " + error['\x6d\x65\x73\x73\x61\x67\x65'];
  } finally {
    console['\x6c\x6f\x67']("parsed", text['\x6c\x65\x6e\x67\x74\x68']);
  }
}
let total = 0;
for (let i = 0; i < 10; i++) {
  if (i === 3) {
    continue;
  }
  if (i === 8) {
    break;
  }
  total += i;
}
let countdown = 5;
const seen = [];
while (countdown > 0) {
  seen['\x70\x75\x73\x68'](countdown);
  countdown -= 2;
}
let rounds = 0;
do {
  rounds++;
} while (rounds < 4);
outer: for (let row = 0; row < 3; row++) {
  for (let col = 0; col < 3; col++) {
    if (col > row) {
      continue outer;
    }
    if (row === 2 && col === 1) {
      break outer;
    }
    total += row * 10 + col;
  }
}
const record = {
  alpha: 1,
  beta: 2
};
const keys = [];
for (const key in record) {
  keys['\x70\x75\x73\x68'](key);
}
console['\x6c\x6f\x67']("classify", [7, -1, 4, "abc", true, undefined, null]['\x6d\x61\x70'](classify)['\x6a\x6f\x69\x6e'](","));
console['\x6c\x6f\x67']("parse", parse("[1,2]")['\x6c\x65\x6e\x67\x74\x68'], parse(""));
console['\x6c\x6f\x67']("loops", total, seen['\x6a\x6f\x69\x6e']("-"), rounds, keys['\x6a\x6f\x69\x6e']("+"));
