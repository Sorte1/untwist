(function () {
  function f(x) {
    "use strict"; const a = [1]; a[0] = function () { return this; }; const me = a[0]`t`; me.join = function () { return 5; }; return a.join();
  }
  var r = f(Date.now() > 0 ? 1 : 2);
  console.log(r === null ? 'null' : Array.isArray(r) ? 'array' : typeof r, String(r));
})();
