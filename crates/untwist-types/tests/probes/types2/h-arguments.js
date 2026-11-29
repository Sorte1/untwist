(function () {
  function poke(list) {
    list[0] = "poked";
  }
  function escapes(a) {
    poke(arguments);
    return a;
  }
  function calls(a, b) {
    arguments[0]("z");
    return b;
  }
  function again(a) {
    if (a === 1) {
      return arguments.callee("again");
    }
    return a;
  }
  function opaque(a) {
    const k = [0][0];
    arguments[k] = "o";
    return a;
  }
  function aliased(a) {
    var c = arguments;
    c[0] = "c";
    return a;
  }
  function spread(a) {
    [arguments[0]] = ["d"];
    return a;
  }
  function target(a) {
    for (arguments[0] of ["e"]) {
    }
    return a;
  }
  function named(a) {
    var arguments;
    arguments[0] = "n";
    return a;
  }
  function parens(a, b) {
    (arguments[0])("z");
    return b;
  }
  console.log(escapes(1), calls(function (v) { this[1] = v; }, 2), again(1), opaque(1), aliased(1), spread(1), target(1), named(1), parens(function (v) { this[1] = v; }, 2));
})();
