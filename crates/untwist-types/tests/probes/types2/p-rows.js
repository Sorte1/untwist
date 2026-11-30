(function () {
  const words = "a,b,c".split(",");
  const total = words.length;
  const joined = words.join("-");
  const re = /x+/g;
  const hit = re.test("xx");
  const day = new Date(0);
  const time = day.getTime();
  const seen = new Set();
  seen.add(1);
  const has = seen.has(1);
  const size = seen.size;
  const keys = Object.keys({ a: 1, b: 2 }).length;
  const bytes = new Uint8Array(4);
  const width = bytes.length;
  const lookup = new Map([[1, "one"]]);
  const known = lookup.has(1);
  const floor = Math.floor(2.5);
  const upper = "abc".toUpperCase();
  const index = [3, 4].indexOf(4);
  const stamp = Date.parse("2020-01-01T00:00:00Z");
  function show(label, value) {
    console.log(label, typeof value, value);
  }
  show("total", total);
  show("joined", joined);
  show("hit", hit);
  show("time", time);
  show("has", has);
  show("size", size);
  show("keys", keys);
  show("width", width);
  show("known", known);
  show("floor", floor);
  show("upper", upper);
  show("index", index);
  show("stamp", stamp);
})();
