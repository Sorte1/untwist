var undefined, NaN, Infinity;
function mk(v) { return { p: v, length: 7 }; }
var r = [];
r.push(typeof (undefined = mk(1)).p);
if ((NaN = mk(2)).p) r.push("nan-p");
var z = (Infinity = mk(3)).length;
console.log(r.join(), z);
