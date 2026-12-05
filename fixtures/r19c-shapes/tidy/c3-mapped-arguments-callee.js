function hh(v) { return "h" + v; }
function g3(fc, x) { var a = arguments; return fc(x = (a[0] = hh).length); }
function g4(fc, x) { return fc(x = (arguments[0] = hh).length); }
function g5(fc, x) { return fc(x = sw(arguments)); }
function sw(a) { a[0] = hh; return 2; }
var o = function (v) { return "orig" + v; };
console.log(g3(o, 0), g4(o, 0), g5(o, 0));
