function f1(v) { return "f1:" + v; }
function f2(v) { return "f2:" + v; }
function* outer() {
  var fs = [f1, f2];
  for (var i = 0; i < 2; i++) {
    var c = fs[i];
    yield function inner(x) { return c(x = step()) + x; };
  }
}
var it = outer();
var inner = it.next().value;
function step() { it.next(); return 1; }
console.log(inner(0));
