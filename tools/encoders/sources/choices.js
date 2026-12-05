var n = 7;
var parity = n % 2 === 0 ? "even" : "odd";
var share = Math.round((3 / 4) * 100);
console.log(n + " is " + parity + "?", share + "%", n > 5 ? "big" : "small");
