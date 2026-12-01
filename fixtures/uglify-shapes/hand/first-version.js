var out = [];
var o = "outer";
function k1(e) { var r = []; r.push(o); var o = e + 1; r.push(o); var o = o * 10; r.push(o); return r.join(); }
out.push(k1(1));
function k2(e) { var r = []; r.push(typeof o); var o = e + 1; r.push(o); var o = o * 10; r.push(o); return r.join(); }
out.push(k2(1));
function w1(e) { var r = []; r.push((x = typeof x) + 1); x = [x]; r.push(x.length); return r.join(); var x; }
out.push(w1(1), w1(1), typeof x);
function w2(e) { y = e; out.push(y); var y = y + 1; out.push(y); y = y * 3; return y; }
out.push(w2(2), typeof y);
(function () {
  var o = 7;
  function q4(e) { out.push(typeof o); var o = /a/.exec(e), o = (o && out.push("A"), /b/.exec(e)); return o ? "B" : "-"; }
  out.push(q4("ab"), q4("a"), q4("c"), o);
  function q5(e) { out.push(o); var o = e + 1; out.push(o); var o = o * 10; return o; }
  out.push(q5(1));
  function q6(e) { var f = function () { return typeof o; }; out.push(f()); var o = e + 1; out.push(o); var o = o * 10; return o + f(); }
  out.push(q6(1));
  var q7 = (e) => { out.push(typeof o); var o = e + 1; out.push(o); var o = o * 10; return o; };
  out.push(q7(2));
})();
function l1(n) { var r = []; for (var i = 0; i < n; i++) r.push(typeof v); var v = n; r.push(v); var v = v + 1; r.push(v); return r.join(); }
out.push(l1(2));
function l2(n) { var r = []; while (n-- > 0) { r.push(String(z)); if (n > 5) var z = 0; } z = n; r.push(z); z = z + 1; r.push(z); return r.join(); }
out.push(l2(2));
function l3(n) { var r = []; if (n) { r.push(typeof u); } var u = n * 2; r.push(u); var u = u + 1; r.push(u); return r.join(); }
out.push(l3(1), l3(0));
function d1(e) { var s; out.push(typeof s); var s = e + 1; out.push(s); var s = s * 10; return s; }
out.push(d1(1));
function d2(s) { out.push(s); s = s + 1; out.push(s); s = s * 10; return s; }
out.push(d2(1));
function d3(e) { var t = e; out.push(t); var t = t + 1; out.push(t); return t; }
out.push(d3(4));
console.log(out.join("\n"));
