var _0 = ["hello, ", "ada", "grace", "linus", "done with ", " guests"];
function greet(name) {
  return _0[0] + name;
}
var guests = [_0[1], _0[2], _0[3]];
for (var i = 0; i < guests.length; i++) {
  console.log(greet(guests[i]));
}
console.log(_0[4] + guests.length + _0[5]);
