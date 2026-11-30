(function () {
  function add(a, b) {
    return a + b;
  }
  function count(a) {
    console.log(arguments.length);
    return a;
  }
  function first(a) {
    console.log(arguments[0]);
    return a;
  }
  function bump(a) {
    arguments[0]++;
    return a;
  }
  function swap(a, b) {
    arguments[1] = "x";
    return b;
  }
  function grow(a) {
    arguments[0] += "z";
    return a;
  }
  function kept(a = 1) {
    arguments[0] = "s";
    return a;
  }
  function strict(a) {
    "use strict";
    arguments[0] = "s";
    return a;
  }
  function late(a) {
    arguments[3] = "s";
    return a;
  }
  console.log(add(1, 2), count(2), first(3), bump(4), swap(5, 6), grow("y"), kept(), strict(5), late(7));
})();
