(function () {
  function f(x) {
    "use strict"; function shadow(l) { l.indexOf = function () { return "i"; }; } const a = [1]; a[0] = function () { shadow(this); return 1; }; const k = a[0]`t`; return a.indexOf(k);
  }
  var r = f(Date.now() > 0 ? 1 : 2);
  console.log(r === null ? 'null' : Array.isArray(r) ? 'array' : typeof r, String(r));
})();
