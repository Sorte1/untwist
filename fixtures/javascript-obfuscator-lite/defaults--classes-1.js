var _0 = ["name", "legs", " no sklaw ", "split", "", "reverse", "join", "sgel ", "lamina", "wings", "describe", " htiw seilf dna ", "sgniw ", "drib", "count", "tac", "worc", "lians", "sort", "compare", "log", "kind", "drib si", "yllat", "add"];
class Animal {
  constructor(name, legs) {
    this[_0[0]] = name;
    this[_0[1]] = legs;
  }
  describe() {
    return this[_0[0]] + _0[2][_0[3]](_0[4])[_0[5]]()[_0[6]](_0[4]) + this[_0[1]] + _0[7][_0[3]](_0[4])[_0[5]]()[_0[6]](_0[4]);
  }
  static compare(left, right) {
    return left[_0[1]] - right[_0[1]];
  }
  get kind() {
    return _0[8][_0[3]](_0[4])[_0[5]]()[_0[6]](_0[4]);
  }
}
class Bird extends Animal {
  constructor(name) {
    super(name, 960929 ^ 960931);
    this[_0[9]] = function () {
      return 231851 ^ 231849;
    }();
  }
  describe() {
    return super[_0[10]]() + _0[11][_0[3]](_0[4])[_0[5]]()[_0[6]](_0[4]) + this[_0[9]] + _0[12][_0[3]](_0[4])[_0[5]]()[_0[6]](_0[4]);
  }
  get kind() {
    return _0[13][_0[3]](_0[4])[_0[5]]()[_0[6]](_0[4]);
  }
}
class Tally {
  count = 466128 ^ 466128;
  add(amount) {
    this[_0[14]] += amount;
    return this;
  }
}
var _ = function (s, h) {
  return s ^ h;
}(189829, 189824);
const _1 = [new Animal(_0[15][_0[3]](_0[4])[_0[5]]()[_0[6]](_0[4]), 959804 ^ 959800), new Bird(_0[16][_0[3]](_0[4])[_0[5]]()[_0[6]](_0[4])), new Animal(_0[17][_0[3]](_0[4])[_0[5]]()[_0[6]](_0[4]), 546209 ^ 546209)];
_ = function () {
  return 419013 ^ 419014;
}();
_1[_0[18]](Animal[_0[19]]);
for (const _2 of _1) {
  console[_0[20]](_2[_0[10]](), _2[_0[21]]);
}
console[_0[20]](_0[22][_0[3]](_0[4])[_0[5]]()[_0[6]](_0[4]), _1[710553 ^ 710552] instanceof Bird, _1[610483 ^ 610482] instanceof Animal);
console[_0[20]](_0[23][_0[3]](_0[4])[_0[5]]()[_0[6]](_0[4]), new Tally()[_0[24]](997579 ^ 997576)[_0[24]](869187 ^ 869191)[_0[14]]);
