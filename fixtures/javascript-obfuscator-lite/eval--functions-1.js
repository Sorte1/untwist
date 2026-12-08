function factorial(n) {
  return eval(String.fromCharCode(110, 60, 61, 49)) ? 1 : eval(String.fromCharCode(110, 42, 102, 97, 99, 116, 111, 114, 105, 97, 108, 40, 110, 45, 49, 41));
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
const double = x => eval(String.fromCharCode(120, 42, 50));
const increment = x => eval(String.fromCharCode(120, 43, 49));
const pipeline = compose(double, increment);
function sum(...values) {
  return values.reduce((total, value) => eval(String.fromCharCode(116, 111, 116, 97, 108, 43, 118, 97, 108, 117, 101)), 0);
}
function greetAll(greeting = "hi", ...names) {
  return names.map(name => eval(String.fromCharCode(103, 114, 101, 101, 116, 105, 110, 103, 43, 34, 32, 34, 43, 110, 97, 109, 101))).join("; ");
}
const counter = makeCounter(10);
counter.next();
counter.next();
console.log("factorial", factorial(7));
console.log("pipeline", pipeline(20));
console.log("counter", counter.next(), counter.reset());
console.log("sum", sum(4, 8, 15, 16, 23, 42));
console.log("greet", greetAll(undefined, "north", "south"));
console.log("apply", Math.max.apply(null, [3, 9, 1]));
