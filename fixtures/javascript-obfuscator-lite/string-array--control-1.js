var _0 = ["number", "negative", "even", "odd", "string", "text of ", "boolean", "undefined", "flag", "other", "empty input", "failed: ", "parsed", "classify", "abc", ",", "parse", "[1,2]", "", "loops", "-", "+"];
function classify(value) {
  switch (typeof value) {
    case _0[0]:
      if (value < 0) {
        return _0[1];
      }
      return value % 2 === 0 ? _0[2] : _0[3];
    case _0[4]:
      return _0[5] + value.length;
    case _0[6]:
    case _0[7]:
      return _0[8];
    default:
      return _0[9];
  }
}
function parse(text) {
  try {
    if (text.length === 0) {
      throw new Error(_0[10]);
    }
    return JSON.parse(text);
  } catch (error) {
    return _0[11] + error.message;
  } finally {
    console.log(_0[12], text.length);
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
  seen.push(countdown);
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
  keys.push(key);
}
console.log(_0[13], [7, -1, 4, _0[14], true, undefined, null].map(classify).join(_0[15]));
console.log(_0[16], parse(_0[17]).length, parse(_0[18]));
console.log(_0[19], total, seen.join(_0[20]), rounds, keys.join(_0[21]));
