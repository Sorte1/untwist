const _0 = require("node:path");
function* _5(start, end, step) {
  for (let value = start; value < end; value += step) {
    yield value;
  }
}
function _6(fn) {
  const cache = new Map();
  return key => {
    if (!cache.has(key)) {
      cache.set(key, fn(key));
    }
    return cache.get(key);
  };
}
const _1 = _6(n => n < 2 ? n : _1(n - 1) + _1(n - 2));
const _2 = new Set(["red", "green", "red", "blue", "green"]);
const _3 = Symbol("tag");
const _4 = {
  [_3]: "hidden",
  visible: "shown"
};
async function _7(label, value) {
  await null;
  return label + "=" + value;
}
async function _8() {
  const results = await Promise.all([_7("first", 1), _7("second", 2)]);
  console.log("async", results.join(", "));
  try {
    await Promise.reject(new Error("rejected on purpose"));
  } catch (error) {
    console.log("caught", error.message);
  }
}
console.log("range", [..._5(0, 20, 6)].join(" "));
console.log("fib", _1(30));
console.log("set", _2.size, [..._2].join("|"));
console.log("symbol", _4[_3], Object.keys(_4).length);
console.log("path", _0.basename("/srv/data/report.txt", ".txt"), _0.extname("x.tar.gz"));
console.log("regex", "2026-11-03".match(/(\d+)-(\d+)-(\d+)/).slice(1).join("/"));
_8().then(() => console.log("finished"));
