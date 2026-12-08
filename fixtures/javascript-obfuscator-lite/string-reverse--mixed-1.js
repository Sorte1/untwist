const path = require("htap:edon".split("").reverse().join(""));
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
const unique = new Set(["der".split("").reverse().join(""), "neerg".split("").reverse().join(""), "der".split("").reverse().join(""), "eulb".split("").reverse().join(""), "neerg".split("").reverse().join("")]);
const tag = Symbol("gat".split("").reverse().join(""));
const tagged = {
  [tag]: "neddih".split("").reverse().join(""),
  visible: "nwohs".split("").reverse().join("")
};
async function delayed(label, value) {
  await null;
  return label + "=" + value;
}
async function main() {
  const results = await Promise.all([delayed("tsrif".split("").reverse().join(""), 1), delayed("dnoces".split("").reverse().join(""), 2)]);
  console.log("cnysa".split("").reverse().join(""), results.join(" ,".split("").reverse().join("")));
  try {
    await Promise.reject(new Error("esoprup no detcejer".split("").reverse().join("")));
  } catch (error) {
    console.log("thguac".split("").reverse().join(""), error.message);
  }
}
console.log("egnar".split("").reverse().join(""), [...range(0, 20, 6)].join(" "));
console.log("bif".split("").reverse().join(""), fib(30));
console.log("tes".split("").reverse().join(""), unique.size, [...unique].join("|"));
console.log("lobmys".split("").reverse().join(""), tagged[tag], Object.keys(tagged).length);
console.log("htap".split("").reverse().join(""), path.basename("txt.troper/atad/vrs/".split("").reverse().join(""), "txt.".split("").reverse().join("")), path.extname("zg.rat.x".split("").reverse().join("")));
console.log("xeger".split("").reverse().join(""), "30-11-6202".split("").reverse().join("").match(/(\d+)-(\d+)-(\d+)/).slice(1).join("/"));
main().then(() => console.log("dehsinif".split("").reverse().join("")));
