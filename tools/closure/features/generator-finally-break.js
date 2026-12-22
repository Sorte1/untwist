const log = [];
function source(items) {
  let at = 0;
  return {
    [Symbol.iterator]() {
      return this;
    },
    next() {
      return at < items.length ? { value: items[at++], done: false } : { value: void 0, done: true };
    },
  };
}
function* scan(items) {
  for (const item of source(items)) {
    try {
      if (item === "end") break;
      yield item;
    } finally {
      log.push("f" + item);
    }
  }
  return "done";
}
console.log([...scan(["a", "end", "b"])].join(","), log.join(","));
