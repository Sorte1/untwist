function classify(value) {
  switch (typeof value) {
    case '\u006e\u0075\u006d\u0062\u0065\u0072':
      if (value < 0) {
        return '\u006e\u0065\u0067\u0061\u0074\u0069\u0076\u0065';
      }
      return value % 2 === 0 ? '\u0065\u0076\u0065\u006e' : '\u006f\u0064\u0064';
    case '\u0073\u0074\u0072\u0069\u006e\u0067':
      return '\u0074\u0065\u0078\u0074\u0020\u006f\u0066\u0020' + value.length;
    case '\u0062\u006f\u006f\u006c\u0065\u0061\u006e':
    case '\u0075\u006e\u0064\u0065\u0066\u0069\u006e\u0065\u0064':
      return '\u0066\u006c\u0061\u0067';
    default:
      return '\u006f\u0074\u0068\u0065\u0072';
  }
}
function parse(text) {
  try {
    if (text.length === 0) {
      throw new Error('\u0065\u006d\u0070\u0074\u0079\u0020\u0069\u006e\u0070\u0075\u0074');
    }
    return JSON.parse(text);
  } catch (error) {
    return '\u0066\u0061\u0069\u006c\u0065\u0064\u003a\u0020' + error.message;
  } finally {
    console.log('\u0070\u0061\u0072\u0073\u0065\u0064', text.length);
  }
}
let total = 0;
for (let i = 0; i < 10; i++) {
  if (i === 3) {
    continue;
  }
  if (i === 8) {
    break;
  }
  total += i;
}
let countdown = 5;
const seen = [];
while (countdown > 0) {
  seen.push(countdown);
  countdown -= 2;
}
let rounds = 0;
do {
  rounds++;
} while (rounds < 4);
outer: for (let row = 0; row < 3; row++) {
  for (let col = 0; col < 3; col++) {
    if (col > row) {
      continue outer;
    }
    if (row === 2 && col === 1) {
      break outer;
    }
    total += row * 10 + col;
  }
}
const record = {
  alpha: 1,
  beta: 2
};
const keys = [];
for (const key in record) {
  keys.push(key);
}
console.log('\u0063\u006c\u0061\u0073\u0073\u0069\u0066\u0079', [7, -1, 4, '\u0061\u0062\u0063', true, undefined, null].map(classify).join('\u002c'));
console.log('\u0070\u0061\u0072\u0073\u0065', parse('\u005b\u0031\u002c\u0032\u005d').length, parse(''));
console.log('\u006c\u006f\u006f\u0070\u0073', total, seen.join('\u002d'), rounds, keys.join('\u002b'));
