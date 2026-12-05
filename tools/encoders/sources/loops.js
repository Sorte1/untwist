var w = [3, 4, 5];
var t = w[1 - 1];
var total = 0;
for (var v of w) total += v;
for (var k in { a: 1, b: 2 }) total += k.length;
function say(s) { console.log("got", s, t, total); }
say("o");
say("c");
say("$");
say("_");
