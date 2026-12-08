var _0 = ["inner", " at depth ", "fruit", "describe", "area", "settings", "json", "entries"];
const inventory = {
  apples: 12,
  pears: 7,
  plums: 30,
  nested: {
    depth: 2,
    label: _0[0]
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
  return item.label + _0[1] + item.depth;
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
console.log(_0[2], apples + pears, Object.keys(others).length);
console.log(_0[3], describe(inventory.nested));
console.log(_0[4], shape.area, scaled.width, scaled.height);
console.log(_0[5], keepSettings.keepAlive, keepSettings.retries);
console.log(_0[6], JSON.stringify({
  total: apples + pears + inventory.plums,
  ok: true
}));
console.log(_0[7], Object.entries({
  left: 1,
  right: 2
}).length);
