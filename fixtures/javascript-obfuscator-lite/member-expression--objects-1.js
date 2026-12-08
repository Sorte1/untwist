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
  return item['\x6c\x61\x62\x65\x6c'] + " at depth " + item['\x64\x65\x70\x74\x68'];
}
const shape = {
  width: 6,
  height: 4,
  get area() {
    return this['\x77\x69\x64\x74\x68'] * this['\x68\x65\x69\x67\x68\x74'];
  },
  scale(factor) {
    return {
      width: this['\x77\x69\x64\x74\x68'] * factor,
      height: this['\x68\x65\x69\x67\x68\x74'] * factor
    };
  }
};
const keepSettings = {
  keepAlive: true,
  retries: 3
};
const scaled = shape['\x73\x63\x61\x6c\x65'](3);
console['\x6c\x6f\x67']("fruit", apples + pears, Object['\x6b\x65\x79\x73'](others)['\x6c\x65\x6e\x67\x74\x68']);
console['\x6c\x6f\x67']("describe", describe(inventory['\x6e\x65\x73\x74\x65\x64']));
console['\x6c\x6f\x67']("area", shape['\x61\x72\x65\x61'], scaled['\x77\x69\x64\x74\x68'], scaled['\x68\x65\x69\x67\x68\x74']);
console['\x6c\x6f\x67']("settings", keepSettings['\x6b\x65\x65\x70\x41\x6c\x69\x76\x65'], keepSettings['\x72\x65\x74\x72\x69\x65\x73']);
console['\x6c\x6f\x67']("json", JSON['\x73\x74\x72\x69\x6e\x67\x69\x66\x79']({
  total: apples + pears + inventory['\x70\x6c\x75\x6d\x73'],
  ok: true
}));
console['\x6c\x6f\x67']("entries", Object['\x65\x6e\x74\x72\x69\x65\x73']({
  left: 1,
  right: 2
})['\x6c\x65\x6e\x67\x74\x68']);
