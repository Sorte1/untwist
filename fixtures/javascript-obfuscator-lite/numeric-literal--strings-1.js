const words = ["lorem", "ipsum", "dolor", "sit", "amet", "consectetur", "adipiscing", "elit"];
const sentence = words.join(" ");
const title = sentence.replace(/\b\w/g, letter => letter.toUpperCase());
const accents = "café naïve façade";
const symbols = "tab\there, newline\\n, quote \" and 'single'";
const glyphs = "雪 → ✓";
const keepVerbatim = "keep this string literal";
function caesar(text, shift) {
  return text.split("").map(ch => {
    const code = ch.charCodeAt(943953 ^ 943953);
    if (code < (654080 ^ 654177) || code > (496907 ^ 497009)) {
      return ch;
    }
    return String.fromCharCode((code - (551648 ^ 551553) + shift) % (678275 ^ 678297) + (332614 ^ 332583));
  }).join("");
}
const template = `${words.length} words, first ${words[575602 ^ 575602]}, last ${words[words.length - (605654 ^ 605655)]}`;
console.log(title);
console.log(caesar("attack at dawn", 318369 ^ 318380));
console.log(accents.toUpperCase(), accents.length);
console.log(symbols);
console.log(glyphs, glyphs.length);
console.log(template);
console.log(keepVerbatim.startsWith("keep"), "padded".padStart(948240 ^ 948250, "."), "trim me  ".trim() + "|");
console.log(["x", "y", "z"].map((s, i) => s.repeat(i + (889108 ^ 889109))).join("/"));
