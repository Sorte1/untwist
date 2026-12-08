var _0 = ["hi", " ", "; ", "factorial", "pipeline", "counter", "sum", "greet", "north", "south", "apply"];
function factorial(n) {
  return n <= 1 ? 1 : n * factorial(n - 1);
}
function compose(first, second) {
  return function (value) {
    return second(first(value));
  };
}
function makeCounter(start) {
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
const double = x => x * 2;
const increment = x => x + 1;
const pipeline = compose(double, increment);
function sum(...values) {
  return values.reduce((total, value) => total + value, 0);
}
function greetAll(greeting = _0[0], ...names) {
  return names.map(name => greeting + _0[1] + name).join(_0[2]);
}
const counter = makeCounter(10);
counter.next();
counter.next();
console.log(_0[3], factorial(7));
console.log(_0[4], pipeline(20));
console.log(_0[5], counter.next(), counter.reset());
console.log(_0[6], sum(4, 8, 15, 16, 23, 42));
console.log(_0[7], greetAll(undefined, _0[8], _0[9]));
console.log(_0[10], Math.max.apply(null, [3, 9, 1]));
