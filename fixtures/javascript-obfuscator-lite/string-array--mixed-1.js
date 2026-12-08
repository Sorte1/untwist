var _0 = ["node:path", "red", "green", "blue", "tag", "hidden", "shown", "=", "first", "second", "async", ", ", "rejected on purpose", "caught", "range", " ", "fib", "set", "|", "symbol", "path", "/srv/data/report.txt", ".txt", "x.tar.gz", "regex", "2026-11-03", "/", "finished"];
const path = require(_0[0]);
function* range(start, end, step) {
  for (let value = start; value < end; value += step) {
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
const fib = memoize(n => n < 2 ? n : fib(n - 1) + fib(n - 2));
const unique = new Set([_0[1], _0[2], _0[1], _0[3], _0[2]]);
const tag = Symbol(_0[4]);
const tagged = {
  [tag]: _0[5],
  visible: _0[6]
};
async function delayed(label, value) {
  await null;
  return label + _0[7] + value;
}
async function main() {
  const results = await Promise.all([delayed(_0[8], 1), delayed(_0[9], 2)]);
  console.log(_0[10], results.join(_0[11]));
  try {
    await Promise.reject(new Error(_0[12]));
  } catch (error) {
    console.log(_0[13], error.message);
  }
}
console.log(_0[14], [...range(0, 20, 6)].join(_0[15]));
console.log(_0[16], fib(30));
console.log(_0[17], unique.size, [...unique].join(_0[18]));
console.log(_0[19], tagged[tag], Object.keys(tagged).length);
console.log(_0[20], path.basename(_0[21], _0[22]), path.extname(_0[23]));
console.log(_0[24], _0[25].match(/(\d+)-(\d+)-(\d+)/).slice(1).join(_0[26]));
main().then(() => console.log(_0[27]));
