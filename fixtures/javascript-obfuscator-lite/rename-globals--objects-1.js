const _0 = {
  apples: 12,
  pears: 7,
  plums: 30,
  nested: {
    depth: 2,
    label: "inner"
  }
};
const _1 = {
  cherries: 99,
  ..._0
};
const {
  apples,
  pears,
  ...others
} = _1;
function _5(item) {
  return item.label + " at depth " + item.depth;
}
const _2 = {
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
const _3 = {
  keepAlive: true,
  retries: 3
};
const _4 = _2.scale(3);
console.log("fruit", apples + pears, Object.keys(others).length);
console.log("describe", _5(_0.nested));
console.log("area", _2.area, _4.width, _4.height);
console.log("settings", _3.keepAlive, _3.retries);
console.log("json", JSON.stringify({
  total: apples + pears + _0.plums,
  ok: true
}));
console.log("entries", Object.entries({
  left: 1,
  right: 2
}).length);
