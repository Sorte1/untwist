function A() {
  var out = [];
  var arr = [function () { this.__proto__ = null; }, 2, 3];
  arr[0]();
  for (var _i = 0, _a = arr; _i < _a.length; _i++) {
    var v = _a[_i];
    out.push(typeof v);
  }
  return out.join(",");
}
console.log(A());
