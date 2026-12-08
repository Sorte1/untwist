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
function greetAll(greeting = '\u0068\u0069', ...names) {
  return names.map(name => greeting + '\u0020' + name).join('\u003b\u0020');
}
const counter = makeCounter(10);
counter.next();
counter.next();
console.log('\u0066\u0061\u0063\u0074\u006f\u0072\u0069\u0061\u006c', factorial(7));
console.log('\u0070\u0069\u0070\u0065\u006c\u0069\u006e\u0065', pipeline(20));
console.log('\u0063\u006f\u0075\u006e\u0074\u0065\u0072', counter.next(), counter.reset());
console.log('\u0073\u0075\u006d', sum(4, 8, 15, 16, 23, 42));
console.log('\u0067\u0072\u0065\u0065\u0074', greetAll(undefined, '\u006e\u006f\u0072\u0074\u0068', '\u0073\u006f\u0075\u0074\u0068'));
console.log('\u0061\u0070\u0070\u006c\u0079', Math.max.apply(null, [3, 9, 1]));
