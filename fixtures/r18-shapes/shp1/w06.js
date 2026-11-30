function t(f){ try { var r = f(); console.log(typeof r, String(r)); } catch (e) { console.log(e.constructor.name); } }
var y = 3n;
t(function () { return Math.pow(Math["constructor"](2n), y); });
t(function () { var p = Math.pow; return p(Math["constructor"](2n), y); });
