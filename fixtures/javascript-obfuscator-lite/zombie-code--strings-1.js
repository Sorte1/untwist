var _ = "_";
const words = ["lorem", "ipsum", "dolor", "sit", "amet", "consectetur", "adipiscing", "elit"];
_ = 6;
var _2 = 3;
const sentence = words.join(" ");
_2 = 0 + 9;
var _3 = 4 + 0;
const title = sentence.replace(/\b\w/g, letter => letter.toUpperCase());
_3 = 2 + 3;
var _4 = 4 + 8;
const accents = "café naïve façade";
_4 = "_4";
var _5 = 6;
const symbols = "tab\there, newline\\n, quote \" and 'single'";
_5 = 1 + 8;
var _6 = 0;
const glyphs = "雪 → ✓";
_6 = 6;
var _7 = "_7";
const keepVerbatim = "keep this string literal";
_7 = 4 + 2;
function caesar(text, shift) {
  return text.split("").map(ch => {
    var _8 = "_8";
    const code = ch.charCodeAt(0);
    _8 = "_8";
    if (code < 97 || code > 122) {
      return ch;
    }
    return String.fromCharCode((code - 97 + shift) % 26 + 97);
  }).join("");
}
var _9 = 9;
const template = `${words.length} words, first ${words[0]}, last ${words[words.length - 1]}`;
_9 = "_9";
console.log(title);
console.log(caesar("attack at dawn", 13));
console.log(accents.toUpperCase(), accents.length);
console.log(symbols);
console.log(glyphs, glyphs.length);
console.log(template);
console.log(keepVerbatim.startsWith("keep"), "padded".padStart(10, "."), "trim me  ".trim() + "|");
console.log(["x", "y", "z"].map((s, i) => s.repeat(i + 1)).join("/"));
