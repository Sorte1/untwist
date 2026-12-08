const words = ['\u006c\u006f\u0072\u0065\u006d', '\u0069\u0070\u0073\u0075\u006d', '\u0064\u006f\u006c\u006f\u0072', '\u0073\u0069\u0074', '\u0061\u006d\u0065\u0074', '\u0063\u006f\u006e\u0073\u0065\u0063\u0074\u0065\u0074\u0075\u0072', '\u0061\u0064\u0069\u0070\u0069\u0073\u0063\u0069\u006e\u0067', '\u0065\u006c\u0069\u0074'];
const sentence = words.join('\u0020');
const title = sentence.replace(/\b\w/g, letter => letter.toUpperCase());
const accents = '\u0063\u0061\u0066\u00e9\u0020\u006e\u0061\u00ef\u0076\u0065\u0020\u0066\u0061\u00e7\u0061\u0064\u0065';
const symbols = '\u0074\u0061\u0062\u0009\u0068\u0065\u0072\u0065\u002c\u0020\u006e\u0065\u0077\u006c\u0069\u006e\u0065\u005c\u006e\u002c\u0020\u0071\u0075\u006f\u0074\u0065\u0020\u0022\u0020\u0061\u006e\u0064\u0020\u0027\u0073\u0069\u006e\u0067\u006c\u0065\u0027';
const glyphs = '\u96ea\u0020\u2192\u0020\u2713';
const keepVerbatim = '\u006b\u0065\u0065\u0070\u0020\u0074\u0068\u0069\u0073\u0020\u0073\u0074\u0072\u0069\u006e\u0067\u0020\u006c\u0069\u0074\u0065\u0072\u0061\u006c';
function caesar(text, shift) {
  return text.split('').map(ch => {
    const code = ch.charCodeAt(0);
    if (code < 97 || code > 122) {
      return ch;
    }
    return String.fromCharCode((code - 97 + shift) % 26 + 97);
  }).join('');
}
const template = `${words.length} words, first ${words[0]}, last ${words[words.length - 1]}`;
console.log(title);
console.log(caesar('\u0061\u0074\u0074\u0061\u0063\u006b\u0020\u0061\u0074\u0020\u0064\u0061\u0077\u006e', 13));
console.log(accents.toUpperCase(), accents.length);
console.log(symbols);
console.log(glyphs, glyphs.length);
console.log(template);
console.log(keepVerbatim.startsWith('\u006b\u0065\u0065\u0070'), '\u0070\u0061\u0064\u0064\u0065\u0064'.padStart(10, '\u002e'), '\u0074\u0072\u0069\u006d\u0020\u006d\u0065\u0020\u0020'.trim() + '\u007c');
console.log(['\u0078', '\u0079', '\u007a'].map((s, i) => s.repeat(i + 1)).join('\u002f'));
