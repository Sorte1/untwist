var pick = process.argv.length > 0 ? "x" : "y";
function same(x, y) {
  return x === y;
}
var box = { k: "k", same: function (x, y) {
  return x === y;
} };
function outer(a) {
  function check(n) {
    if (typeof n === "string") {
      const trap = function () {
        while (true) {}
      };
      return trap();
    }
    check(++n);
  }
  try {
    if (a) {
      return pick === "x" ? check : pick;
    } else {
      check(0);
    }
  } catch (e) {}
}
(function () {
  var text = outer("init") + "chain";
  console.log(new RegExp("function *\\( *\\)").test(text), new RegExp("\\+\\+ *(?:[a-zA-Z_$][0-9a-zA-Z_$]*)", "i").test(text));
  console.log("done");
})();
