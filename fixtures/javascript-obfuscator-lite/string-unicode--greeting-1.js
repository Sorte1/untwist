function greet(name) {
  return '\u0068\u0065\u006c\u006c\u006f\u002c\u0020' + name;
}
var guests = ['\u0061\u0064\u0061', '\u0067\u0072\u0061\u0063\u0065', '\u006c\u0069\u006e\u0075\u0073'];
for (var i = 0; i < guests.length; i++) {
  console.log(greet(guests[i]));
}
console.log('\u0064\u006f\u006e\u0065\u0020\u0077\u0069\u0074\u0068\u0020' + guests.length + '\u0020\u0067\u0075\u0065\u0073\u0074\u0073');
