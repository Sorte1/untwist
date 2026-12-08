function factorial(n) {
  return n <= (271149 ^ 271148) ? 768793 ^ 768792 : n * factorial(n - (205393 ^ 205392));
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
      count += 537537 ^ 537536;
      return count;
    },
    reset: function () {
      count = start;
      return count;
    }
  };
}
const double = x => x * (236453 ^ 236455);
const increment = x => x + (736645 ^ 736644);
const pipeline = compose(double, increment);
function sum(...values) {
  return values.reduce((total, value) => total + value, 171258 ^ 171258);
}
function greetAll(greeting = "hi", ...names) {
  return names.map(name => greeting + " " + name).join("; ");
}
const counter = makeCounter(793748 ^ 793758);
counter.next();
counter.next();
console.log("factorial", factorial(366522 ^ 366525));
console.log("pipeline", pipeline(522831 ^ 522843));
console.log("counter", counter.next(), counter.reset());
console.log("sum", sum(674001 ^ 674005, 464645 ^ 464653, 278848 ^ 278863, 844313 ^ 844297, 264004 ^ 264019, 896316 ^ 896278));
console.log("greet", greetAll(undefined, "north", "south"));
console.log("apply", Math.max.apply(null, [908932 ^ 908935, 936301 ^ 936292, 872714 ^ 872715]));
