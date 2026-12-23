import { retried } from './retry';

export class ModuleLoader {
  readonly loaded: Promise<WebAssembly.Module>;
  readonly #compile: () => Promise<WebAssembly.Module>;
  #resolve: (module: WebAssembly.Module) => void = () => undefined;
  #attempt: Promise<WebAssembly.Module> | null = null;

  constructor(compile: () => Promise<WebAssembly.Module>) {
    this.#compile = compile;
    this.loaded = new Promise((resolve) => {
      this.#resolve = resolve;
    });
  }

  load(): Promise<WebAssembly.Module> {
    if (this.#attempt === null) {
      this.#attempt = retried(this.#compile);
      this.#attempt.then(this.#resolve, () => {
        this.#attempt = null;
      });
    }
    return this.#attempt;
  }
}
