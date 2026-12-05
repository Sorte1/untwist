function t(f){ try { var r = f(); console.log(typeof r, String(r)); } catch (e) { console.log(e.constructor.name); } }
var s = { Math: { pow: function () { return "mine"; }, max: function () { return 9; } } };
t(function () { var a = 2; with (s) { return Math.pow(a, 3); } });
t(function () { var a = 2; with (s) { return Math.max(a, 3); } });
