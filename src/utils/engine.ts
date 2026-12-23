import { invoke, isTauri } from "@tauri-apps/api/core";
import type { ExportFormat, VectorizationRequest, VectorizationResult } from "../types/vectorization";

interface WasmExports {
  default: (moduleOrPath?: string | URL) => Promise<unknown>;
  vectorize_image_json: (requestJson: string) => string;
  export_vector_bytes: (svg: string, format: string) => Uint8Array;
}

let wasmModulePromise: Promise<WasmExports> | null = null;

async function loadWasmEngine(): Promise<WasmExports> {
  if (!wasmModulePromise) {
    wasmModulePromise = (async () => {
      const base = (import.meta.env.BASE_URL ?? "/").replace(/\/?$/, "/");
      const jsUrl = `${base}wasm/vectorlab_wasm.js`;
      try {
        const mod = (await import(/* @vite-ignore */ jsUrl)) as WasmExports;
        await mod.default(`${base}wasm/vectorlab_wasm_bg.wasm`);
        return mod;
      } catch {
        wasmModulePromise = null;
        throw new Error(
          "The local Rust engine runs inside the VectorLab desktop app (npm run tauri dev) or in browser mode after building WebAssembly (npm run build:wasm).",
        );
      }
    })();
  }
  return wasmModulePromise;
}

export async function runLocalVectorization(
  request: VectorizationRequest,
): Promise<VectorizationResult> {
  if (isTauri()) {
    return invoke<VectorizationResult>("vectorize_image", { request });
  }
  const wasm = await loadWasmEngine();
  const started = performance.now();
  const json = wasm.vectorize_image_json(JSON.stringify(request));
  const result = JSON.parse(json) as VectorizationResult;
  if (result.processingTimeMs === 0) {
    result.processingTimeMs = Math.round(performance.now() - started);
  }
  return result;
}

export async function encodeVectorForBrowser(
  svg: string,
  format: ExportFormat,
): Promise<Uint8Array> {
  if (format === "svg") {
    return new TextEncoder().encode(svg);
  }
  const wasm = await loadWasmEngine();
  return wasm.export_vector_bytes(svg, format);
}

const MIME_BY_FORMAT: Record<ExportFormat, string> = {
  svg: "image/svg+xml",
  pdf: "application/pdf",
  eps: "application/postscript",
  dxf: "application/dxf",
};

export function downloadVectorBytes(
  bytes: Uint8Array,
  filename: string,
  format: ExportFormat,
): void {
  const safeBytes = new Uint8Array(bytes.byteLength);
  safeBytes.set(bytes);
  const blob = new Blob([safeBytes], { type: MIME_BY_FORMAT[format] });
  const url = URL.createObjectURL(blob);
  const link = document.createElement("a");
  link.href = url;
  link.download = `${filename.replace(/\.[^.]+$/, "") || "vectorlab"}.${format}`;
  link.click();
  setTimeout(() => URL.revokeObjectURL(url), 500);
}
