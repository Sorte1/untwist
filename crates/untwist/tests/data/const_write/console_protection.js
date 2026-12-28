const c = (function () {
  let f = true;
  return function (a, b) {
    const g = f ? function () { if (b) { const r = b.apply(a, arguments); b = null; return r; } } : function () {};
    f = false;
    return g;
  };
})();
const s = c(this, function () {
  const getGlobal = function () {
    let g;
    try { g = Function('return (function() ' + '{}.constructor("return this")( )' + ');')(); } catch (e) { g = window; }
    return g;
  };
  const that = getGlobal();
  const con = that.console = that.console || {};
  const methods = ["log", "warn", "info", "error", "exception", "table", "trace"];
  for (let i = 0; i < methods.length; i++) {
    const fn = c.constructor.prototype.bind(c);
    const name = methods[i];
    const orig = con[name] || fn;
    fn.__proto__ = c.bind(c);
    fn.toString = orig.toString.bind(orig);
    con[name] = fn;
  }
});
s();
console.log("x");
