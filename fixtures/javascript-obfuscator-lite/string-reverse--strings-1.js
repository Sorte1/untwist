const words = ["merol".split("").reverse().join(""), "muspi".split("").reverse().join(""), "rolod".split("").reverse().join(""), "tis".split("").reverse().join(""), "tema".split("").reverse().join(""), "rutetcesnoc".split("").reverse().join(""), "gnicsipida".split("").reverse().join(""), "tile".split("").reverse().join("")];
const sentence = words.join(" ");
const title = sentence.replace(/\b\w/g, letter => letter.toUpperCase());
const accents = "eda\xE7af ev\xEFan \xE9fac".split("").reverse().join("");
const symbols = "'elgnis' dna \" etouq ,n\\enilwen ,ereh\tbat".split("").reverse().join("");
const glyphs = "\u2713 \u2192 \u96EA".split("").reverse().join("");
const keepVerbatim = "laretil gnirts siht peek".split("").reverse().join("");
function caesar(text, shift) {
  return text.split("").map(ch => {
    const code = ch.charCodeAt(0);
    if (code < 97 || code > 122) {
      return ch;
    }
    return String.fromCharCode((code - 97 + shift) % 26 + 97);
  }).join("");
}
const template = `${words.length} words, first ${words[0]}, last ${words[words.length - 1]}`;
console.log(title);
console.log(caesar("nwad ta kcatta".split("").reverse().join(""), 13));
console.log(accents.toUpperCase(), accents.length);
console.log(symbols);
console.log(glyphs, glyphs.length);
console.log(template);
console.log(keepVerbatim.startsWith("peek".split("").reverse().join("")), "deddap".split("").reverse().join("").padStart(10, "."), "  em mirt".split("").reverse().join("").trim() + "|");
console.log(["x", "y", "z"].map((s, i) => s.repeat(i + 1)).join("/"));
