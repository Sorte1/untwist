function _4(n) {
  return n <= 1 ? 1 : n * _4(n - 1);
}
function _5(first, second) {
  return function (value) {
    return second(first(value));
  };
}
function _6(start) {
  var count = start;
  return {
    next: function () {
      count += 1;
      return count;
    },
    reset: function () {
      count = start;
      return count;
    }
  };
}
const _0 = x => x * 2;
const _1 = x => x + 1;
const _2 = _5(_0, _1);
function _7(...values) {
  return values.reduce((total, value) => total + value, 0);
}
function _8(greeting = "hi", ...names) {
  return names.map(name => greeting + " " + name).join("; ");
}
const _3 = _6(10);
_3.next();
_3.next();
console.log("factorial", _4(7));
console.log("pipeline", _2(20));
console.log("counter", _3.next(), _3.reset());
console.log("sum", _7(4, 8, 15, 16, 23, 42));
console.log("greet", _8(undefined, "north", "south"));
console.log("apply", Math.max.apply(null, [3, 9, 1]));
