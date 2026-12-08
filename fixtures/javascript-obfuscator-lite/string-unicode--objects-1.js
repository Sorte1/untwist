const inventory = {
  apples: 12,
  pears: 7,
  plums: 30,
  nested: {
    depth: 2,
    label: '\u0069\u006e\u006e\u0065\u0072'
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
  return item.label + '\u0020\u0061\u0074\u0020\u0064\u0065\u0070\u0074\u0068\u0020' + item.depth;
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
console.log('\u0066\u0072\u0075\u0069\u0074', apples + pears, Object.keys(others).length);
console.log('\u0064\u0065\u0073\u0063\u0072\u0069\u0062\u0065', describe(inventory.nested));
console.log('\u0061\u0072\u0065\u0061', shape.area, scaled.width, scaled.height);
console.log('\u0073\u0065\u0074\u0074\u0069\u006e\u0067\u0073', keepSettings.keepAlive, keepSettings.retries);
console.log('\u006a\u0073\u006f\u006e', JSON.stringify({
  total: apples + pears + inventory.plums,
  ok: true
}));
console.log('\u0065\u006e\u0074\u0072\u0069\u0065\u0073', Object.entries({
  left: 1,
  right: 2
}).length);
