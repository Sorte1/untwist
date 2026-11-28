function f(s) { var p = Math.pow; with (s) { return p(2, "3"); } }
console.log(f({ p: function () { return "mine"; } }), f({}));
