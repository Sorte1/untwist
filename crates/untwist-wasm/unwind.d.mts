export declare const WASM_TARGET: string;
export declare const WASM_OPT_FEATURES: readonly string[];
export declare function wasmCargoArgs(features?: readonly string[], crate?: string): string[];
export declare function wasmCargoEnv(env?: Record<string, string | undefined>): Record<string, string | undefined>;
export declare function sectionIds(bytes: Uint8Array): number[];
export declare function unwinds(bytes: Uint8Array): boolean;
export declare function assertUnwinds(bytes: Uint8Array, path: string): void;
