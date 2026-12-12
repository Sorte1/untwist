import { format } from "node:util";

export const VERSION = "2.4.1";

export function label(name, count) {
  return format("%s x%d", name, count);
}

export default class Inventory {
  #items = new Map();

  add(name, count = 1) {
    this.#items.set(name, (this.#items.get(name) ?? 0) + count);
    return this;
  }

  get size() {
    return this.#items.size;
  }

  *entries() {
    for (const [name, count] of [...this.#items].sort()) yield label(name, count);
  }
}

const delay = (value) => new Promise((done) => setTimeout(() => done(value), 1));

const stock = new Inventory().add("bolt", 4).add("nut").add("bolt", 2).add("washer", 7);
for (const line of stock.entries()) console.log(line);
console.log("kinds", stock.size, "version", VERSION);
console.log("top-level this", typeof this);
console.log("strict", (function () { return this === undefined; })());
const loaded = await delay(stock.size * 3);
console.log("awaited", loaded);
console.log("meta", typeof import.meta.url);
