function f(n) {
  var g = () => arguments.length;
  if (n > 1) {
    return g();
  }
  return "small" + g();
}
console.log(f(1, 2, 3), f(5));
