var o = { p: 2 }, n = 0;
var sc = { get o() { n++; return o; } };
function f(s) { with (s) { o.p = Math.pow(o.p, 2); } }
f(sc);
console.log(n, o.p);
