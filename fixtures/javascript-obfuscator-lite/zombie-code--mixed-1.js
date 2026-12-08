var _ = 1;
const path = require("node:path");
_ = 4;
function* range(start, end, step) {
  for (let value = start; value < end; value += step) {
    yield value;
  }
}
function memoize(fn) {
  var _2 = 8;
  const cache = new Map();
  _2 = "_2";
  return key => {
    if (!cache.has(key)) {
      cache.set(key, fn(key));
    }
    return cache.get(key);
  };
}
var _3 = 9 + 0;
const fib = memoize(n => n < 2 ? n : fib(n - 1) + fib(n - 2));
_3 = "_3";
var _4 = 2 + 1;
const unique = new Set(["red", "green", "red", "blue", "green"]);
_4 = 1;
var _5 = 3 + 4;
const tag = Symbol("tag");
_5 = 0 + 4;
var _6 = "_6";
const tagged = {
  [tag]: "hidden",
  visible: "shown"
};
_6 = "_6";
async function delayed(label, value) {
  await null;
  return label + "=" + value;
}
async function main() {
  var _7 = 0 + 5;
  const results = await Promise.all([delayed("first", 1), delayed("second", 2)]);
  _7 = 4;
  console.log("async", results.join(", "));
  try {
    await Promise.reject(new Error("rejected on purpose"));
  } catch (error) {
    console.log("caught", error.message);
  }
}
console.log("range", [...range(0, 20, 6)].join(" "));
console.log("fib", fib(30));
console.log("set", unique.size, [...unique].join("|"));
console.log("symbol", tagged[tag], Object.keys(tagged).length);
console.log("path", path.basename("/srv/data/report.txt", ".txt"), path.extname("x.tar.gz"));
console.log("regex", "2026-11-03".match(/(\d+)-(\d+)-(\d+)/).slice(1).join("/"));
main().then(() => console.log("finished"));
