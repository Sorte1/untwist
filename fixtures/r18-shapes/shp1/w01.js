var log = [];
var o = { p: 2 };
var sc = { get o() { log.push("get o"); return o; } };
with (sc) { o.p = o.p ** 3; }
console.log(log.join(","), o.p);
