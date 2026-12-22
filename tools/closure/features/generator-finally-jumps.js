const log = [];
function* skipping(items) {
  let i = 0;
  while (i < items.length) {
    const item = items[i];
    try {
      if (item === "skip") continue;
      if (item === "stop") break;
      yield item;
    } finally {
      i++;
      yield "f" + i;
    }
  }
  return "done";
}
console.log([...skipping(["a", "skip", "b"])].join(","));
console.log([...skipping(["a", "stop", "b"])].join(","));
function* nested(rounds) {
  outer: for (let i = 0; i < rounds; i++) {
    try {
      for (let j = 0; j < 3; j++) {
        try {
          if (j === 1 && i === 0) continue outer;
          if (j === 2) break outer;
          yield i + ":" + j;
        } finally {
          log.push("in" + i + j);
          yield "in";
        }
      }
    } finally {
      log.push("out" + i);
      yield "out";
    }
  }
  yield "end";
}
console.log([...nested(3)].join(","));
console.log(log.join(","));
const it = nested(2);
console.log(JSON.stringify([it.next(), it.return(4), it.next(), it.next(), it.next()]));
async function retry(tasks) {
  const out = [];
  let i = 0;
  while (i < tasks.length) {
    try {
      const value = await tasks[i]();
      if (value === null) continue;
      if (value === "quit") break;
      out.push(value);
    } catch (e) {
      out.push("e:" + e);
    } finally {
      i++;
      await null;
    }
  }
  return out.join();
}
const tasks = [
  async () => 1,
  async () => null,
  async () => {
    await null;
    throw "x";
  },
  async () => 2,
  async () => "quit",
  async () => 3,
];
retry(tasks).then((value) => console.log(value));
