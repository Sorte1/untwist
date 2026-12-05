import { zipSync, type Zippable } from 'fflate';
import type { RestoredComponent } from './components/components';
import type { BundleInfo } from './module-tree';

export function isSafeRelative(path: string): boolean {
  if (path === '' || path.startsWith('/') || path.includes('\\')) {
    return false;
  }
  if (path.split('/').some((segment) => segment === '..')) {
    return false;
  }
  const first = path.split('/')[0] ?? '';
  return !(first.length >= 2 && first[1] === ':');
}

export interface ZipPlan {
  readonly files: Zippable;
  readonly refused: readonly string[];
}

const encoder = new TextEncoder();
const strToU8 = (text: string): Uint8Array => encoder.encode(text);
const BUNDLE_JSON = 'bundle.json';
const DEOBFUSCATED = 'deobfuscated.js';

function place(files: Zippable, refused: string[], path: string, text: string): void {
  if (isSafeRelative(path) && !Object.hasOwn(files, path)) {
    files[path] = strToU8(text);
  } else {
    refused.push(path);
  }
}

export function zipPlan(bundleJson: string | null, bundle: BundleInfo | null, codes: readonly string[], stdout: string, components: readonly RestoredComponent[] = []): ZipPlan {
  const files: Zippable = Object.assign(Object.create(null) as Zippable, { [DEOBFUSCATED]: strToU8(stdout) });
  if (bundleJson !== null) {
    files[BUNDLE_JSON] = strToU8(bundleJson);
  }
  const refused: string[] = [];
  bundle?.modules.forEach((module, index) => place(files, refused, module.path, codes[index] ?? ''));
  for (const component of components) {
    place(files, refused, component.path, component.code);
  }
  return { files, refused };
}

export function zipBytes(plan: ZipPlan): ReturnType<typeof zipSync> {
  return zipSync(plan.files, { level: 6 });
}
