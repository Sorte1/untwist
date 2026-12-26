var pick = process.argv.length > 0 ? "x" : "y";
function outer(a) {
  function check(n) {
    if (typeof n === "string") {
      if (false) {
        return function () {};
      }
      return pick;
    }
    check(++n);
  }
  try {
    if (a) {
      return check;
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
