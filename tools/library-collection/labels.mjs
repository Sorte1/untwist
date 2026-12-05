const LABEL_COLUMN = 2;
const ROLE_COLUMN = 5;

export function tableLabels(text) {
  const lines = text.split("\n");
  const labels = new Set();
  let strings = [];
  for (let at = 0; at < lines.length; at++) {
    const [section, count] = lines[at].split("\t");
    const size = Number(count);
    if (section === "#strings") strings = lines.slice(at + 1, at + 1 + size);
    if (section === "#rows") {
      for (const row of lines.slice(at + 1, at + 1 + size)) {
        const columns = row.split("\t");
        if (columns[ROLE_COLUMN] !== "o") labels.add(strings[Number(columns[LABEL_COLUMN])]);
      }
    }
    if (section === "#strings" || section === "#lists" || section === "#rows") at += size;
  }
  return labels;
}
