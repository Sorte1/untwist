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
function greetAll(greeting = "ih".split("").reverse().join(""), ...names) {
  return names.map(name => greeting + " " + name).join(" ;".split("").reverse().join(""));
}
const counter = makeCounter(10);
counter.next();
counter.next();
console.log("lairotcaf".split("").reverse().join(""), factorial(7));
console.log("enilepip".split("").reverse().join(""), pipeline(20));
console.log("retnuoc".split("").reverse().join(""), counter.next(), counter.reset());
console.log("mus".split("").reverse().join(""), sum(4, 8, 15, 16, 23, 42));
console.log("teerg".split("").reverse().join(""), greetAll(undefined, "htron".split("").reverse().join(""), "htuos".split("").reverse().join("")));
console.log("ylppa".split("").reverse().join(""), Math.max.apply(null, [3, 9, 1]));
