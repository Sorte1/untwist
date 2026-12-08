const path = require("node:path");
function* range(start, end, step) {
  for (let value = start; eval(String.fromCharCode(118, 97, 108, 117, 101, 60, 101, 110, 100)); value += step) {
    yield value;
  }
}
function memoize(fn) {
  const cache = new Map();
  return key => {
    if (!cache.has(key)) {
      cache.set(key, fn(key));
    }
    return cache.get(key);
  };
}
const fib = memoize(n => eval(String.fromCharCode(110, 60, 50)) ? n : eval(String.fromCharCode(102, 105, 98, 40, 110, 45, 49, 41, 43, 102, 105, 98, 40, 110, 45, 50, 41)));
const unique = new Set(["red", "green", "red", "blue", "green"]);
const tag = Symbol("tag");
const tagged = {
  [tag]: "hidden",
  visible: "shown"
};
async function delayed(label, value) {
  await null;
  return eval(String.fromCharCode(108, 97, 98, 101, 108, 43, 34, 61, 34, 43, 118, 97, 108, 117, 101));
}
async function main() {
  const results = await Promise.all([delayed("first", 1), delayed("second", 2)]);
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
