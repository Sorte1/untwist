function table() {
  var o = {}; o.k = "alpha"; const words = [o.k, "beta", "gamma", "log", "same", "other", "delta"];
  table = function () { return words; };
  return table();
}
function dec(index, key) {
  index = index - 100;
  const words = table();
  let word = words[index];
  return word;
}
function change(o) { if (o) { o.aw = 891; } return o; }
function Changer(o) { o.aw = 891; }
var hold = [];
function main() {
  const C = { aw: 890, ax: 7 };
  const D = C;
  function pick(a, b) { return dec(a - D.aw, b); }
  function outer(a) {
    function check(n) {
      if (typeof n === "string") {
        if (pick(994, 1) !== pick(994, 2)) { return function () {}; } return "p";
      }
      check(++n);
    }
    try { if (a) { return check; } else { check(0); } } catch (e) {}
  }
  if (pick(994, 1) !== pick(994, 2)) {  }
  var text = outer("init") + "chain";
  console.log(new RegExp("function *\\( *\\)").test(text), new RegExp("\\+\\+ *(?:[a-zA-Z_$][0-9a-zA-Z_$]*)", "i").test(text));
  console.log(pick(990, 1), pick(991, 2), pick(996, 3));
}
try { main(); } catch (e) { console.log("T", e && e.name, e && e.message); }
