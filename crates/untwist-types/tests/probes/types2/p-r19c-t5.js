(function () {
  function f(x) {
    "use strict"; function own(l) { Object.defineProperty(l, "join", { value: function () { return 5; } }); } const a = [1]; a[0] = function () { own(this); }; a[0]`t`; return a.join();
  }
  var r = f(Date.now() > 0 ? 1 : 2);
  console.log(r === null ? 'null' : Array.isArray(r) ? 'array' : typeof r, String(r));
})();
