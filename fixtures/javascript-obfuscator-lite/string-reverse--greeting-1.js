function greet(name) {
  return " ,olleh".split("").reverse().join("") + name;
}
var guests = ["ada".split("").reverse().join(""), "ecarg".split("").reverse().join(""), "sunil".split("").reverse().join("")];
for (var i = 0; i < guests.length; i++) {
  console.log(greet(guests[i]));
}
console.log(" htiw enod".split("").reverse().join("") + guests.length + "stseug ".split("").reverse().join(""));
