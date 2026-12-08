function classify(value) {
  switch (typeof value) {
    case "number":
      if (eval(String.fromCharCode(118, 97, 108, 117, 101, 60, 48))) {
        return "negative";
      }
      return eval(String.fromCharCode(118, 97, 108, 117, 101, 37, 50, 61, 61, 61, 48)) ? "even" : "odd";
    case "string":
      return eval(String.fromCharCode(34, 116, 101, 120, 116, 32, 111, 102, 32, 34, 43, 118, 97, 108, 117, 101, 46, 108, 101, 110, 103, 116, 104));
    case "boolean":
    case "undefined":
      return "flag";
    default:
      return "other";
  }
}
function parse(text) {
  try {
    if (eval(String.fromCharCode(116, 101, 120, 116, 46, 108, 101, 110, 103, 116, 104, 61, 61, 61, 48))) {
      throw new Error("empty input");
    }
    return JSON.parse(text);
  } catch (error) {
    return eval(String.fromCharCode(34, 102, 97, 105, 108, 101, 100, 58, 32, 34, 43, 101, 114, 114, 111, 114, 46, 109, 101, 115, 115, 97, 103, 101));
  } finally {
    console.log("parsed", text.length);
  }
}
let total = 0;
for (let i = 0; eval(String.fromCharCode(105, 60, 49, 48)); eval(String.fromCharCode(105, 43, 43))) {
  if (eval(String.fromCharCode(105, 61, 61, 61, 51))) {
    continue;
  }
  if (eval(String.fromCharCode(105, 61, 61, 61, 56))) {
    break;
  }
  total += i;
}
let countdown = 5;
const seen = [];
while (eval(String.fromCharCode(99, 111, 117, 110, 116, 100, 111, 119, 110, 62, 48))) {
  seen.push(countdown);
  countdown -= 2;
}
let rounds = 0;
do {
  eval(String.fromCharCode(114, 111, 117, 110, 100, 115, 43, 43));
} while (eval(String.fromCharCode(114, 111, 117, 110, 100, 115, 60, 52)));
outer: for (let row = 0; eval(String.fromCharCode(114, 111, 119, 60, 51)); eval(String.fromCharCode(114, 111, 119, 43, 43))) {
  for (let col = 0; eval(String.fromCharCode(99, 111, 108, 60, 51)); eval(String.fromCharCode(99, 111, 108, 43, 43))) {
    if (eval(String.fromCharCode(99, 111, 108, 62, 114, 111, 119))) {
      continue outer;
    }
    if (eval(String.fromCharCode(114, 111, 119, 61, 61, 61, 50)) && eval(String.fromCharCode(99, 111, 108, 61, 61, 61, 49))) {
      break outer;
    }
    total += eval(String.fromCharCode(114, 111, 119, 42, 49, 48, 43, 99, 111, 108));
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
console.log("classify", [7, -1, 4, "abc", true, undefined, null].map(classify).join(","));
console.log("parse", parse("[1,2]").length, parse(""));
console.log("loops", total, seen.join("-"), rounds, keys.join("+"));
