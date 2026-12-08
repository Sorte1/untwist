function greet(name) {
  return "hello, " + name;
}
var _ = "_";
var guests = ["ada", "grace", "linus"];
_ = 1 + 4;
for (var i = 0; i < guests.length; i++) {
  console.log(greet(guests[i]));
}
console.log("done with " + guests.length + " guests");
