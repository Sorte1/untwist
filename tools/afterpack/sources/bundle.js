;(() => {
function greet(name) {
  return "hello, " + name;
}

var guests = ["ada", "grace", "linus"];
for (var i = 0; i < guests.length; i++) {
  console.log(greet(guests[i]));
}
console.log("done with " + guests.length + " guests");
})();
;(() => {
function factorial(n) {
  return n <= 1 ? 1 : n * factorial(n - 1);
}

function compose(first, second) {
  return function (value) {
    return second(first(value));
  };
}

function makeCounter(start) {
  var count = start;
  return {
    next: function () {
      count += 1;
      return count;
    },
    reset: function () {
      count = start;
      return count;
    },
  };
}

const double = (x) => x * 2;
const increment = (x) => x + 1;
const pipeline = compose(double, increment);

function sum(...values) {
  return values.reduce((total, value) => total + value, 0);
}

function greetAll(greeting = "hi", ...names) {
  return names.map((name) => greeting + " " + name).join("; ");
}

const counter = makeCounter(10);
counter.next();
counter.next();
console.log("factorial", factorial(7));
console.log("pipeline", pipeline(20));
console.log("counter", counter.next(), counter.reset());
console.log("sum", sum(4, 8, 15, 16, 23, 42));
console.log("greet", greetAll(undefined, "north", "south"));
console.log("apply", Math.max.apply(null, [3, 9, 1]));
})();
;(() => {
const inventory = {
  apples: 12,
  pears: 7,
  plums: 30,
  nested: { depth: 2, label: "inner" },
};

const extra = { cherries: 99, ...inventory };
const { apples, pears, ...others } = extra;

function describe(item) {
  return item.label + " at depth " + item.depth;
}

const shape = {
  width: 6,
  height: 4,
  get area() {
    return this.width * this.height;
  },
  scale(factor) {
    return { width: this.width * factor, height: this.height * factor };
  },
};

const keepSettings = { keepAlive: true, retries: 3 };
const scaled = shape.scale(3);
console.log("fruit", apples + pears, Object.keys(others).length);
console.log("describe", describe(inventory.nested));
console.log("area", shape.area, scaled.width, scaled.height);
console.log("settings", keepSettings.keepAlive, keepSettings.retries);
console.log("json", JSON.stringify({ total: apples + pears + inventory.plums, ok: true }));
console.log("entries", Object.entries({ left: 1, right: 2 }).length);
})();
;(() => {
class Animal {
  constructor(name, legs) {
    this.name = name;
    this.legs = legs;
  }

  describe() {
    return this.name + " walks on " + this.legs + " legs";
  }

  static compare(left, right) {
    return left.legs - right.legs;
  }

  get kind() {
    return "animal";
  }
}

class Bird extends Animal {
  constructor(name) {
    super(name, 2);
    this.wings = 2;
  }

  describe() {
    return super.describe() + " and flies with " + this.wings + " wings";
  }

  get kind() {
    return "bird";
  }
}

class Tally {
  count = 0;

  add(amount) {
    this.count += amount;
    return this;
  }
}

const zoo = [new Animal("cat", 4), new Bird("crow"), new Animal("snail", 0)];
zoo.sort(Animal.compare);
for (const creature of zoo) {
  console.log(creature.describe(), creature.kind);
}
console.log("is bird", zoo[1] instanceof Bird, zoo[1] instanceof Animal);
console.log("tally", new Tally().add(3).add(4).count);
})();
;(() => {
function classify(value) {
  switch (typeof value) {
    case "number":
      if (value < 0) {
        return "negative";
      }
      return value % 2 === 0 ? "even" : "odd";
    case "string":
      return "text of " + value.length;
    case "boolean":
    case "undefined":
      return "flag";
    default:
      return "other";
  }
}

function parse(text) {
  try {
    if (text.length === 0) {
      throw new Error("empty input");
    }
    return JSON.parse(text);
  } catch (error) {
    return "failed: " + error.message;
  } finally {
    console.log("parsed", text.length);
  }
}

let total = 0;
for (let i = 0; i < 10; i++) {
  if (i === 3) {
    continue;
  }
  if (i === 8) {
    break;
  }
  total += i;
}

let countdown = 5;
const seen = [];
while (countdown > 0) {
  seen.push(countdown);
  countdown -= 2;
}

let rounds = 0;
do {
  rounds++;
} while (rounds < 4);

outer: for (let row = 0; row < 3; row++) {
  for (let col = 0; col < 3; col++) {
    if (col > row) {
      continue outer;
    }
    if (row === 2 && col === 1) {
      break outer;
    }
    total += row * 10 + col;
  }
}

const record = { alpha: 1, beta: 2 };
const keys = [];
for (const key in record) {
  keys.push(key);
}

console.log("classify", [7, -1, 4, "abc", true, undefined, null].map(classify).join(","));
console.log("parse", parse("[1,2]").length, parse(""));
console.log("loops", total, seen.join("-"), rounds, keys.join("+"));
})();
;(() => {
const words = ["lorem", "ipsum", "dolor", "sit", "amet", "consectetur", "adipiscing", "elit"];
const sentence = words.join(" ");
const title = sentence.replace(/\b\w/g, (letter) => letter.toUpperCase());
const accents = "café naïve façade";
const symbols = "tab\there, newline\\n, quote \" and 'single'";
const glyphs = "雪 → ✓";
const keepVerbatim = "keep this string literal";

function caesar(text, shift) {
  return text
    .split("")
    .map((ch) => {
      const code = ch.charCodeAt(0);
      if (code < 97 || code > 122) {
        return ch;
      }
      return String.fromCharCode(((code - 97 + shift) % 26) + 97);
    })
    .join("");
}

const template = `${words.length} words, first ${words[0]}, last ${words[words.length - 1]}`;
console.log(title);
console.log(caesar("attack at dawn", 13));
console.log(accents.toUpperCase(), accents.length);
console.log(symbols);
console.log(glyphs, glyphs.length);
console.log(template);
console.log(keepVerbatim.startsWith("keep"), "padded".padStart(10, "."), "trim me  ".trim() + "|");
console.log(["x", "y", "z"].map((s, i) => s.repeat(i + 1)).join("/"));
})();
;(() => {
const path = require("node:path");

function* range(start, end, step) {
  for (let value = start; value < end; value += step) {
    yield value;
  }
}

function memoize(fn) {
  const cache = new Map();
  return (key) => {
    if (!cache.has(key)) {
      cache.set(key, fn(key));
    }
    return cache.get(key);
  };
}

const fib = memoize((n) => (n < 2 ? n : fib(n - 1) + fib(n - 2)));
const unique = new Set(["red", "green", "red", "blue", "green"]);
const tag = Symbol("tag");
const tagged = { [tag]: "hidden", visible: "shown" };

async function delayed(label, value) {
  await null;
  return label + "=" + value;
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
})();
;(() => {
function area(width, height) {
  return width * height;
}

var sides = [3, 4, 5];
var perimeter = sides[0] + sides[1] + sides[sides.length - 1];
console.log("area", area(3, 4), 3 * 4, 10 / 4, 7 - 9, 1 + 2);
console.log("perimeter", perimeter, perimeter / 2);
console.log("mixed", 2 * 3 + 4, (8 - 3) * (2 + 1), 100 / 8 - 0.5);
})();
