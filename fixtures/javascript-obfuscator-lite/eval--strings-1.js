const words = ["lorem", "ipsum", "dolor", "sit", "amet", "consectetur", "adipiscing", "elit"];
const sentence = words.join(" ");
const title = sentence.replace(/\b\w/g, letter => letter.toUpperCase());
const accents = "café naïve façade";
const symbols = "tab\there, newline\\n, quote \" and 'single'";
const glyphs = "雪 → ✓";
const keepVerbatim = "keep this string literal";
function caesar(text, shift) {
  return text.split("").map(ch => {
    const code = ch.charCodeAt(0);
    if (eval(String.fromCharCode(99, 111, 100, 101, 60, 57, 55)) || eval(String.fromCharCode(99, 111, 100, 101, 62, 49, 50, 50))) {
      return ch;
    }
    return String.fromCharCode(eval(String.fromCharCode(40, 99, 111, 100, 101, 45, 57, 55, 43, 115, 104, 105, 102, 116, 41, 37, 50, 54, 43, 57, 55)));
  }).join("");
}
const template = `${words.length} words, first ${words[0]}, last ${words[eval(String.fromCharCode(119, 111, 114, 100, 115, 46, 108, 101, 110, 103, 116, 104, 45, 49))]}`;
console.log(title);
console.log(caesar("attack at dawn", 13));
console.log(accents.toUpperCase(), accents.length);
console.log(symbols);
console.log(glyphs, glyphs.length);
console.log(template);
console.log(keepVerbatim.startsWith("keep"), "padded".padStart(10, "."), eval(String.fromCharCode(34, 116, 114, 105, 109, 32, 109, 101, 32, 32, 34, 46, 116, 114, 105, 109, 40, 41, 43, 34, 124, 34)));
console.log(["x", "y", "z"].map((s, i) => s.repeat(eval(String.fromCharCode(105, 43, 49)))).join("/"));
