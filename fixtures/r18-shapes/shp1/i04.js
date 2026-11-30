function B() {
  var log = [];
  var arr = [1, 2, 3];
  arr.__proto__ = Object.create(Array.prototype, { [Symbol.iterator]: { value: function () { var i = 0; return { next: function () { return { done: i++ > 0, value: "it" }; }, return: function () { log.push("return"); return {}; } }; } } });
  for (var _i = 0, _a = arr; _i < _a.length; _i++) { var v = _a[_i]; log.push(v); if (v) break; }
  return log.join(",");
}
console.log(B());
