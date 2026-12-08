const _0 = ["lorem", "ipsum", "dolor", "sit", "amet", "consectetur", "adipiscing", "elit"];
const _1 = _0.join(" ");
const _2 = _1.replace(/\b\w/g, letter => letter.toUpperCase());
const _3 = "café naïve façade";
const _4 = "tab\there, newline\\n, quote \" and 'single'";
const _5 = "雪 → ✓";
const _6 = "keep this string literal";
function _8(text, shift) {
  return text.split("").map(ch => {
    const code = ch.charCodeAt(0);
    if (code < 97 || code > 122) {
      return ch;
    }
    return String.fromCharCode((code - 97 + shift) % 26 + 97);
  }).join("");
}
const _7 = `${_0.length} words, first ${_0[0]}, last ${_0[_0.length - 1]}`;
console.log(_2);
console.log(_8("attack at dawn", 13));
console.log(_3.toUpperCase(), _3.length);
console.log(_4);
console.log(_5, _5.length);
console.log(_7);
console.log(_6.startsWith("keep"), "padded".padStart(10, "."), "trim me  ".trim() + "|");
console.log(["x", "y", "z"].map((s, i) => s.repeat(i + 1)).join("/"));
