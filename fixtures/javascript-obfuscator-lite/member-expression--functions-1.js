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
  return values['\x72\x65\x64\x75\x63\x65']((total, value) => total + value, 0);
}
function greetAll(greeting = "hi", ...names) {
  return names['\x6d\x61\x70'](name => greeting + " " + name)['\x6a\x6f\x69\x6e']("; ");
}
const counter = makeCounter(10);
counter['\x6e\x65\x78\x74']();
counter['\x6e\x65\x78\x74']();
console['\x6c\x6f\x67']("factorial", factorial(7));
console['\x6c\x6f\x67']("pipeline", pipeline(20));
console['\x6c\x6f\x67']("counter", counter['\x6e\x65\x78\x74'](), counter['\x72\x65\x73\x65\x74']());
console['\x6c\x6f\x67']("sum", sum(4, 8, 15, 16, 23, 42));
console['\x6c\x6f\x67']("greet", greetAll(undefined, "north", "south"));
console['\x6c\x6f\x67']("apply", Math['\x6d\x61\x78']['\x61\x70\x70\x6c\x79'](null, [3, 9, 1]));
