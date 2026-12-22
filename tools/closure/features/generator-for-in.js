function* entries(object) {
  for (const key in object) {
    if (key === "skip") continue;
    if (key === "stop") break;
    yield key + "=" + object[key];
  }
}
console.log([...entries({ "a": 1, "skip": 2, "b": 3, "stop": 4, "c": 5 })].join(","));
console.log([...entries(["x", "y"])].join(","), [...entries(null)].length);
async function total(object) {
  let sum = 0;
  for (const key in object) sum += await Promise.resolve(object[key]);
  return sum;
}
total({ "x": 1, "y": 2, "z": 3 }).then((value) => console.log("total", value));
