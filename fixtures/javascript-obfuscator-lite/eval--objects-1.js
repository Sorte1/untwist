const inventory = {
  apples: 12,
  pears: 7,
  plums: 30,
  nested: {
    depth: 2,
    label: "inner"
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
  return eval(String.fromCharCode(105, 116, 101, 109, 46, 108, 97, 98, 101, 108, 43, 34, 32, 97, 116, 32, 100, 101, 112, 116, 104, 32, 34, 43, 105, 116, 101, 109, 46, 100, 101, 112, 116, 104));
}
const shape = {
  width: 6,
  height: 4,
  get area() {
    return eval(String.fromCharCode(116, 104, 105, 115, 46, 119, 105, 100, 116, 104, 42, 116, 104, 105, 115, 46, 104, 101, 105, 103, 104, 116));
  },
  scale(factor) {
    return {
      width: eval(String.fromCharCode(116, 104, 105, 115, 46, 119, 105, 100, 116, 104, 42, 102, 97, 99, 116, 111, 114)),
      height: eval(String.fromCharCode(116, 104, 105, 115, 46, 104, 101, 105, 103, 104, 116, 42, 102, 97, 99, 116, 111, 114))
    };
  }
};
const keepSettings = {
  keepAlive: true,
  retries: 3
};
const scaled = shape.scale(3);
console.log("fruit", eval(String.fromCharCode(97, 112, 112, 108, 101, 115, 43, 112, 101, 97, 114, 115)), Object.keys(others).length);
console.log("describe", describe(inventory.nested));
console.log("area", shape.area, scaled.width, scaled.height);
console.log("settings", keepSettings.keepAlive, keepSettings.retries);
console.log("json", JSON.stringify({
  total: eval(String.fromCharCode(97, 112, 112, 108, 101, 115, 43, 112, 101, 97, 114, 115, 43, 105, 110, 118, 101, 110, 116, 111, 114, 121, 46, 112, 108, 117, 109, 115)),
  ok: true
}));
console.log("entries", Object.entries({
  left: 1,
  right: 2
}).length);
