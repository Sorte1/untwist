var log = [];
var obj = { p: 2 };
Object.defineProperty(this, "g", { get: function () { log.push("get g"); return obj; }, configurable: true });
g.p = Math.pow(g.p, 3);
var n = 0;
Object.defineProperty(this, "h", { get: function () { log.push("get h"); return 2; }, set: function (v) { log.push("set h " + v); }, configurable: true });
h = Math.pow(h, 3);
console.log(log.join(","), obj.p);
