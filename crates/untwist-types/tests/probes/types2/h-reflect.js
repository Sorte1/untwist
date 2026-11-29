(function () {
  const k = "__pro" + "to__".slice(0);
  const k2 = "call" + "er".slice(0);
  function g() { const c = [][k2]; if (c && !g.done) { g.done = true; c("str"); } }
  Reflect.set(Array.prototype, k, g);
  function f(a) { console.log(typeof a); g(); return a; }
  const r = f(1);
  function s(a) { "use strict"; console.log(typeof a); g(); return a; }
  const r2 = s(1);
  console.log(typeof r, typeof r2);
})();
