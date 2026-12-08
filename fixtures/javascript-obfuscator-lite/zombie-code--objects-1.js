var _ = 7 + 0;
const inventory = {
  apples: 12,
  pears: 7,
  plums: 30,
  nested: {
    depth: 2,
    label: "inner"
  }
};
_ = 7;
var _2 = 9;
const extra = {
  cherries: 99,
  ...inventory
};
_2 = "_2";
const {
  apples,
  pears,
  ...others
} = extra;
function describe(item) {
  return item.label + " at depth " + item.depth;
}
var _3 = 8;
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
_3 = "_3";
var _4 = "_4";
const keepSettings = {
  keepAlive: true,
  retries: 3
};
_4 = 8 + 9;
var _5 = "_5";
const scaled = shape.scale(3);
_5 = 0 + 8;
console.log("fruit", apples + pears, Object.keys(others).length);
console.log("describe", describe(inventory.nested));
console.log("area", shape.area, scaled.width, scaled.height);
console.log("settings", keepSettings.keepAlive, keepSettings.retries);
console.log("json", JSON.stringify({
  total: apples + pears + inventory.plums,
  ok: true
}));
console.log("entries", Object.entries({
  left: 1,
  right: 2
}).length);
