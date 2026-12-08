var _0 = ["lorem", "ipsum", "dolor", "sit", "amet", "consectetur", "adipiscing", "elit", " ", "caf\xE9 na\xEFve fa\xE7ade", "tab\there, newline\\n, quote \" and 'single'", "\u96EA \u2192 \u2713", "keep this string literal", "", "attack at dawn", "keep", "padded", ".", "trim me  ", "|", "x", "y", "z", "/"];
const words = [_0[0], _0[1], _0[2], _0[3], _0[4], _0[5], _0[6], _0[7]];
const sentence = words.join(_0[8]);
const title = sentence.replace(/\b\w/g, letter => letter.toUpperCase());
const accents = _0[9];
const symbols = _0[10];
const glyphs = _0[11];
const keepVerbatim = _0[12];
function caesar(text, shift) {
  return text.split(_0[13]).map(ch => {
    const code = ch.charCodeAt(0);
    if (code < 97 || code > 122) {
      return ch;
    }
    return String.fromCharCode((code - 97 + shift) % 26 + 97);
  }).join(_0[13]);
}
const template = `${words.length} words, first ${words[0]}, last ${words[words.length - 1]}`;
console.log(title);
console.log(caesar(_0[14], 13));
console.log(accents.toUpperCase(), accents.length);
console.log(symbols);
console.log(glyphs, glyphs.length);
console.log(template);
console.log(keepVerbatim.startsWith(_0[15]), _0[16].padStart(10, _0[17]), _0[18].trim() + _0[19]);
console.log([_0[20], _0[21], _0[22]].map((s, i) => s.repeat(i + 1)).join(_0[23]));
