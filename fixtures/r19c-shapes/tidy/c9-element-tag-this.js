function A() {
  var out = [];
  var arr = [1, 2, 3];
  arr[0] = function () { this[Symbol.iterator] = function* () { yield "it"; }; };
  arr[0]`x`;
  for (var _i = 0, _a = arr; _i < _a.length; _i++) {
    var v = _a[_i];
    out.push(typeof v);
  }
  return out.join(",");
}
console.log(A());
