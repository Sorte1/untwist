(function () {
  function f(x) {
    "use strict"; function shadow(l) { l.join = function () { return 5; }; } const a = [1]; a[0] = function () { shadow(this); }; a[0]`t`; return a.join();
  }
  var r = f(Date.now() > 0 ? 1 : 2);
  console.log(r === null ? 'null' : Array.isArray(r) ? 'array' : typeof r, String(r));
})();
