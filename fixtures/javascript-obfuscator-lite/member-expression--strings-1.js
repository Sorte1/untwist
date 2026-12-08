const words = ["lorem", "ipsum", "dolor", "sit", "amet", "consectetur", "adipiscing", "elit"];
const sentence = words['\x6a\x6f\x69\x6e'](" ");
const title = sentence['\x72\x65\x70\x6c\x61\x63\x65'](/\b\w/g, letter => letter['\x74\x6f\x55\x70\x70\x65\x72\x43\x61\x73\x65']());
const accents = "café naïve façade";
const symbols = "tab\there, newline\\n, quote \" and 'single'";
const glyphs = "雪 → ✓";
const keepVerbatim = "keep this string literal";
function caesar(text, shift) {
  return text['\x73\x70\x6c\x69\x74']("")['\x6d\x61\x70'](ch => {
    const code = ch['\x63\x68\x61\x72\x43\x6f\x64\x65\x41\x74'](0);
    if (code < 97 || code > 122) {
      return ch;
    }
    return String['\x66\x72\x6f\x6d\x43\x68\x61\x72\x43\x6f\x64\x65']((code - 97 + shift) % 26 + 97);
  })['\x6a\x6f\x69\x6e']("");
}
const template = `${words['\x6c\x65\x6e\x67\x74\x68']} words, first ${words[0]}, last ${words[words['\x6c\x65\x6e\x67\x74\x68'] - 1]}`;
console['\x6c\x6f\x67'](title);
console['\x6c\x6f\x67'](caesar("attack at dawn", 13));
console['\x6c\x6f\x67'](accents['\x74\x6f\x55\x70\x70\x65\x72\x43\x61\x73\x65'](), accents['\x6c\x65\x6e\x67\x74\x68']);
console['\x6c\x6f\x67'](symbols);
console['\x6c\x6f\x67'](glyphs, glyphs['\x6c\x65\x6e\x67\x74\x68']);
console['\x6c\x6f\x67'](template);
console['\x6c\x6f\x67'](keepVerbatim['\x73\x74\x61\x72\x74\x73\x57\x69\x74\x68']("keep"), "padded"['\x70\x61\x64\x53\x74\x61\x72\x74'](10, "."), "trim me  "['\x74\x72\x69\x6d']() + "|");
console['\x6c\x6f\x67'](["x", "y", "z"]['\x6d\x61\x70']((s, i) => s['\x72\x65\x70\x65\x61\x74'](i + 1))['\x6a\x6f\x69\x6e']("/"));
