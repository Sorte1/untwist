const path = require("node:path");
function* range(start, end, step) {
  for (let value = start; value < end; value += step) {
    yield value;
  }
}
function memoize(fn) {
  const cache = new Map();
  return key => {
    if (!cache['\x68\x61\x73'](key)) {
      cache['\x73\x65\x74'](key, fn(key));
    }
    return cache['\x67\x65\x74'](key);
  };
}
const fib = memoize(n => n < 2 ? n : fib(n - 1) + fib(n - 2));
const unique = new Set(["red", "green", "red", "blue", "green"]);
const tag = Symbol("tag");
const tagged = {
  [tag]: "hidden",
  visible: "shown"
};
async function delayed(label, value) {
  await null;
  return label + "=" + value;
}
async function main() {
  const results = await Promise['\x61\x6c\x6c']([delayed("first", 1), delayed("second", 2)]);
  console['\x6c\x6f\x67']("async", results['\x6a\x6f\x69\x6e'](", "));
  try {
    await Promise['\x72\x65\x6a\x65\x63\x74'](new Error("rejected on purpose"));
  } catch (error) {
    console['\x6c\x6f\x67']("caught", error['\x6d\x65\x73\x73\x61\x67\x65']);
  }
}
console['\x6c\x6f\x67']("range", [...range(0, 20, 6)]['\x6a\x6f\x69\x6e'](" "));
console['\x6c\x6f\x67']("fib", fib(30));
console['\x6c\x6f\x67']("set", unique['\x73\x69\x7a\x65'], [...unique]['\x6a\x6f\x69\x6e']("|"));
console['\x6c\x6f\x67']("symbol", tagged[tag], Object['\x6b\x65\x79\x73'](tagged)['\x6c\x65\x6e\x67\x74\x68']);
console['\x6c\x6f\x67']("path", path['\x62\x61\x73\x65\x6e\x61\x6d\x65']("/srv/data/report.txt", ".txt"), path['\x65\x78\x74\x6e\x61\x6d\x65']("x.tar.gz"));
console['\x6c\x6f\x67']("regex", "2026-11-03"['\x6d\x61\x74\x63\x68'](/(\d+)-(\d+)-(\d+)/)['\x73\x6c\x69\x63\x65'](1)['\x6a\x6f\x69\x6e']("/"));
main()['\x74\x68\x65\x6e'](() => console['\x6c\x6f\x67']("finished"));
