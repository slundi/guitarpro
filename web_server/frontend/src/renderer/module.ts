// Our renderer's WebAssembly module (renderer_wasm, built into `pkg/` by
// `just renderer-web`), fetched the first time a score is drawn with it.

import type * as Renderer from "./pkg/renderer_wasm";

export type { Drawing, Font, Score } from "./pkg/renderer_wasm";
export interface LoadedRenderer {
  wasm: typeof Renderer;
  /** Bravura, from the module. */
  font: Renderer.Font;
}

let loading: Promise<LoadedRenderer> | null = null;

/** The module, once; asked again after a failure (the server was away). */
export function loadRenderer(): Promise<LoadedRenderer> {
  loading ??= load().catch((error: unknown) => {
    loading = null;
    throw error;
  });
  return loading;
}

async function load(): Promise<LoadedRenderer> {
  const wasm = await import("./pkg/renderer_wasm");
  // The .wasm beside its glue code; Vite gives it its address.
  await wasm.default();
  return { wasm, font: wasm.Font.bravura() };
}
