var seen = [];
Object.defineProperty(this, "cfg", { get: function () { try { seen.push(String(f.arguments[0]())); } catch (e) { seen.push(e.constructor.name); } return 1; } });
function f(inner) {
  var a = cfg, p = Math.pow;
  function inner() { return p(2, "3"); }
  return inner();
}
console.log(f(0), seen.join());
