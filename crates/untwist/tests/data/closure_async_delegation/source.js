const log = [];
async function* inner(tag) {
  try {
    yield tag + 1;
    await null;
    yield tag + 2;
  } finally {
    log.push(tag + ":closed");
  }
  return tag + ":done";
}
async function* outer() {
  const first = yield* inner("a");
  yield first;
  const second = yield* [10, Promise.resolve(20)];
  yield String(second);
  return "outer:done";
}
async function* early() {
  yield* inner("b");
}
async function main() {
  const seen = [];
  for await (const v of outer()) seen.push(v);
  const it = early();
  const stops = [await it.next(), await it.return("stop"), await it.next()];
  const thrower = early();
  await thrower.next();
  let caught = "none";
  try {
    await thrower.throw(new Error("boom"));
  } catch (err) {
    caught = err.message;
  }
  const done = outer();
  const all = [];
  for (let step = await done.next(); !step.done; step = await done.next()) all.push(step.value);
  console.log(seen.join(","), JSON.stringify(stops), caught, all.length, log.join(","));
}
main();
