const path = require('\u006e\u006f\u0064\u0065\u003a\u0070\u0061\u0074\u0068');
function* range(start, end, step) {
  for (let value = start; value < end; value += step) {
    yield value;
  }
}
function memoize(fn) {
  const cache = new Map();
  return key => {
    if (!cache.has(key)) {
      cache.set(key, fn(key));
    }
    return cache.get(key);
  };
}
const fib = memoize(n => n < 2 ? n : fib(n - 1) + fib(n - 2));
const unique = new Set(['\u0072\u0065\u0064', '\u0067\u0072\u0065\u0065\u006e', '\u0072\u0065\u0064', '\u0062\u006c\u0075\u0065', '\u0067\u0072\u0065\u0065\u006e']);
const tag = Symbol('\u0074\u0061\u0067');
const tagged = {
  [tag]: '\u0068\u0069\u0064\u0064\u0065\u006e',
  visible: '\u0073\u0068\u006f\u0077\u006e'
};
async function delayed(label, value) {
  await null;
  return label + '\u003d' + value;
}
async function main() {
  const results = await Promise.all([delayed('\u0066\u0069\u0072\u0073\u0074', 1), delayed('\u0073\u0065\u0063\u006f\u006e\u0064', 2)]);
  console.log('\u0061\u0073\u0079\u006e\u0063', results.join('\u002c\u0020'));
  try {
    await Promise.reject(new Error('\u0072\u0065\u006a\u0065\u0063\u0074\u0065\u0064\u0020\u006f\u006e\u0020\u0070\u0075\u0072\u0070\u006f\u0073\u0065'));
  } catch (error) {
    console.log('\u0063\u0061\u0075\u0067\u0068\u0074', error.message);
  }
}
console.log('\u0072\u0061\u006e\u0067\u0065', [...range(0, 20, 6)].join('\u0020'));
console.log('\u0066\u0069\u0062', fib(30));
console.log('\u0073\u0065\u0074', unique.size, [...unique].join('\u007c'));
console.log('\u0073\u0079\u006d\u0062\u006f\u006c', tagged[tag], Object.keys(tagged).length);
console.log('\u0070\u0061\u0074\u0068', path.basename('\u002f\u0073\u0072\u0076\u002f\u0064\u0061\u0074\u0061\u002f\u0072\u0065\u0070\u006f\u0072\u0074\u002e\u0074\u0078\u0074', '\u002e\u0074\u0078\u0074'), path.extname('\u0078\u002e\u0074\u0061\u0072\u002e\u0067\u007a'));
console.log('\u0072\u0065\u0067\u0065\u0078', '\u0032\u0030\u0032\u0036\u002d\u0031\u0031\u002d\u0030\u0033'.match(/(\d+)-(\d+)-(\d+)/).slice(1).join('\u002f'));
main().then(() => console.log('\u0066\u0069\u006e\u0069\u0073\u0068\u0065\u0064'));
