var log = [];
var obj = { p: 2 };
Object.defineProperty(this, "g", { get: function () { log.push("get g"); return obj; }, configurable: true });
g.p = g.p ** 3;
console.log(log.join(","), obj.p);
