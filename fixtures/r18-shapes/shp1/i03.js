function A() {
  var out = [];
  var arr = [1, 2, 3];
  arr.__proto__ = null;
  for (var _i = 0, _a = arr; _i < _a.length; _i++) {
    var v = _a[_i];
    out.push(v);
  }
  return out.join(",");
}
console.log(A());
