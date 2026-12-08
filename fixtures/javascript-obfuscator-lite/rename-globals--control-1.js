function _6(value) {
  switch (typeof value) {
    case "number":
      if (value < 0) {
        return "negative";
      }
      return value % 2 === 0 ? "even" : "odd";
    case "string":
      return "text of " + value.length;
    case "boolean":
    case "undefined":
      return "flag";
    default:
      return "other";
  }
}
function _7(text) {
  try {
    if (text.length === 0) {
      throw new Error("empty input");
    }
    return JSON.parse(text);
  } catch (error) {
    return "failed: " + error.message;
  } finally {
    console.log("parsed", text.length);
  }
}
let _0 = 0;
for (let i = 0; i < 10; i++) {
  if (i === 3) {
    continue;
  }
  if (i === 8) {
    break;
  }
  _0 += i;
}
let _1 = 5;
const _2 = [];
while (_1 > 0) {
  _2.push(_1);
  _1 -= 2;
}
let _3 = 0;
do {
  _3++;
} while (_3 < 4);
outer: for (let row = 0; row < 3; row++) {
  for (let col = 0; col < 3; col++) {
    if (col > row) {
      continue outer;
    }
    if (row === 2 && col === 1) {
      break outer;
    }
    _0 += row * 10 + col;
  }
}
const _4 = {
  alpha: 1,
  beta: 2
};
const _5 = [];
for (const key in _4) {
  _5.push(key);
}
console.log("classify", [7, -1, 4, "abc", true, undefined, null].map(_6).join(","));
console.log("parse", _7("[1,2]").length, _7(""));
console.log("loops", _0, _2.join("-"), _3, _5.join("+"));
