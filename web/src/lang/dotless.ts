export interface Checked {
  problems_json(): string;
  free(): void;
}

const UNFINISHED_DOT = /^\s*(\?\.|\.)(?!\.)/;

export function withoutDot(text: string, from: number, name: string): string | null {
  const end = from + name.length;
  if (text.slice(from, end) !== name) {
    return null;
  }
  const found = UNFINISHED_DOT.exec(text.slice(end));
  const dot = found?.[1];
  if (found === null || dot === undefined) {
    return null;
  }
  const after = end + found[0].length;
  return `${text.slice(0, after - dot.length)}${' '.repeat(dot.length)}${text.slice(after)}`;
}

export class DotlessAnalysis<A extends Checked> {
  readonly #analyze: (text: string) => A;
  #text: string | null = null;
  #from: number | null = null;
  #analysis: A | null = null;

  constructor(analyze: (text: string) => A) {
    this.#analyze = analyze;
  }

  follow(text: string | null): void {
    this.#drop();
    this.#text = text;
  }

  at(from: number, name: string): A | null {
    if (this.#text === null) {
      return null;
    }
    if (this.#from !== from) {
      this.#drop();
      this.#from = from;
      this.#analysis = this.#clean(withoutDot(this.#text, from, name));
    }
    return this.#analysis;
  }

  #clean(text: string | null): A | null {
    if (text === null) {
      return null;
    }
    const analysis = this.#analyze(text);
    if (analysis.problems_json() === '[]') {
      return analysis;
    }
    analysis.free();
    return null;
  }

  #drop(): void {
    this.#analysis?.free();
    this.#analysis = null;
    this.#from = null;
  }
}
