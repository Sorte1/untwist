const inventory = {
  apples: 12,
  pears: 7,
  plums: 30,
  nested: {
    depth: 2,
    label: "renni".split("").reverse().join("")
  }
};
const extra = {
  cherries: 99,
  ...inventory
};
const {
  apples,
  pears,
  ...others
} = extra;
function describe(item) {
  return item.label + " htped ta ".split("").reverse().join("") + item.depth;
}
const shape = {
  width: 6,
  height: 4,
  get area() {
    return this.width * this.height;
  },
  scale(factor) {
    return {
      width: this.width * factor,
      height: this.height * factor
    };
  }
};
const keepSettings = {
  keepAlive: true,
  retries: 3
};
const scaled = shape.scale(3);
console.log("tiurf".split("").reverse().join(""), apples + pears, Object.keys(others).length);
console.log("ebircsed".split("").reverse().join(""), describe(inventory.nested));
console.log("aera".split("").reverse().join(""), shape.area, scaled.width, scaled.height);
console.log("sgnittes".split("").reverse().join(""), keepSettings.keepAlive, keepSettings.retries);
console.log("nosj".split("").reverse().join(""), JSON.stringify({
  total: apples + pears + inventory.plums,
  ok: true
}));
console.log("seirtne".split("").reverse().join(""), Object.entries({
  left: 1,
  right: 2
}).length);
