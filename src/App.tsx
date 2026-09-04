import { invoke, isTauri } from "@tauri-apps/api/core";
import { save } from "@tauri-apps/plugin-dialog";
import { useEffect, useRef, useState } from "react";
import { AboutModal } from "./components/AboutModal";
import { Inspector } from "./components/Inspector";
import { ModeRail } from "./components/ModeRail";
import { TopBar } from "./components/TopBar";
import { Workspace } from "./components/Workspace";
import type { InspectorMode, ProcessingMode, SourceImage, VectorizationOptions, VectorizationRequest, VectorizationResult } from "./types/vectorization";
import { DEFAULT_OPTIONS } from "./types/vectorization";
import { downloadSvg, validateVectorSvg } from "./utils/svg";

const ACCEPTED_TYPES = new Set(["image/png", "image/jpeg", "image/webp", "image/bmp"]);

function readDimensions(url: string): Promise<{ width: number; height: number }> {
  return new Promise((resolve, reject) => {
    const image = new Image();
    image.onload = () => resolve({ width: image.naturalWidth, height: image.naturalHeight });
    image.onerror = () => reject(new Error("The image could not be decoded."));
    image.src = url;
  });
}

function formatUserError(cause: unknown): string {
  const message = cause instanceof Error ? cause.message : String(cause);
  if (/resvg|rendering invariant|tiny-skia/i.test(message)) {
    return "VectorLab couldn't process this image geometry. Try saving it as a standard PNG or JPEG and opening it again.";
  }
  if (/decode|unsupported image format|corrupt/i.test(message)) {
    return "This file appears to be corrupted or in an unsupported format. Please use PNG, JPEG, WebP, or BMP.";
  }
  if (/empty/i.test(message)) {
    return "The selected file is empty. Please choose a valid image file.";
  }
  if (/unsafe svg/i.test(message)) {
    return "The generated vector geometry failed safety validation. Please try another mode or asset.";
  }
  return message;
}

export default function App() {
  const [source, setSource] = useState<SourceImage | null>(null);
  const [result, setResult] = useState<VectorizationResult | null>(null);
  const [options, setOptions] = useState<VectorizationOptions>(DEFAULT_OPTIONS);
  const [inspectorMode, setInspectorMode] = useState<InspectorMode>("artwork");
  const [zoomIndex, setZoomIndex] = useState(1);
  const [isAboutOpen, setIsAboutOpen] = useState(false);
  const [isProcessing, setIsProcessing] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const fileInput = useRef<HTMLInputElement>(null);
  const requestVersion = useRef(0);

  useEffect(() => {
    document.documentElement.classList.toggle("tauri", isTauri());
    return () => document.documentElement.classList.remove("tauri");
  }, []);

  useEffect(() => () => { if (source) URL.revokeObjectURL(source.url); }, [source]);

  const runVectorization = async (image: SourceImage, nextOptions: VectorizationOptions) => {
    const version = ++requestVersion.current;
    setIsProcessing(true);
    setError(null);
    try {
      if (!isTauri()) throw new Error("The local Rust engine runs inside the VectorLab desktop app. Start it with npm run tauri dev.");
      const request: VectorizationRequest = { filename: image.file.name, bytes: image.bytes, options: nextOptions };
      const nextResult = await invoke<VectorizationResult>("vectorize_image", { request });
      const validation = validateVectorSvg(nextResult.svg);
      if (!validation.valid) throw new Error(`Unsafe SVG rejected: ${validation.reason}`);
      if (version === requestVersion.current) setResult(nextResult);
    } catch (cause) {
      if (version === requestVersion.current) setError(formatUserError(cause));
    } finally {
      if (version === requestVersion.current) setIsProcessing(false);
    }
  };

  const loadFile = async (file: File) => {
    if (!ACCEPTED_TYPES.has(file.type) && !/\.(png|jpe?g|webp|bmp)$/i.test(file.name)) {
      setError("Choose a PNG, JPEG, WebP, or BMP image.");
      return;
    }
    if (file.size > 64 * 1024 * 1024) {
      setError("VectorLab accepts images up to 64 MB.");
      return;
    }
    const url = URL.createObjectURL(file);
    try {
      const [buffer, dimensions] = await Promise.all([file.arrayBuffer(), readDimensions(url)]);
      if (source) URL.revokeObjectURL(source.url);
      const image = { file, url, bytes: Array.from(new Uint8Array(buffer)), ...dimensions };
      setSource(image);
      setResult(null);
      await runVectorization(image, options);
    } catch (cause) {
      URL.revokeObjectURL(url);
      setError(formatUserError(cause));
    }
  };

  const setProcessingMode = (mode: ProcessingMode) => {
    const next = { ...options, mode };
    setOptions(next);
    if (source) void runVectorization(source, next);
  };

  const updateOptions = (next: VectorizationOptions) => {
    setOptions(next);
    if (source) void runVectorization(source, next);
  };

  const copySvg = async () => {
    if (!result) return;
    try {
      await navigator.clipboard.writeText(result.svg);
    } catch {
      setError("Failed to copy SVG to clipboard.");
    }
  };

  const exportSvg = async () => {
    if (!result || !source) return;
    const validation = validateVectorSvg(result.svg);
    if (!validation.valid) { setError(validation.reason ?? "SVG validation failed"); return; }
    if (!isTauri()) { downloadSvg(result.svg, source.file.name); return; }
    const path = await save({
      defaultPath: `${source.file.name.replace(/\.[^.]+$/, "")}.svg`,
      filters: [{ name: "Scalable Vector Graphics", extensions: ["svg"] }],
    });
    if (path) await invoke("export_svg", { path, svg: result.svg });
  };

  const reset = () => {
    requestVersion.current++;
    if (source) URL.revokeObjectURL(source.url);
    setSource(null);
    setResult(null);
    setError(null);
    setIsProcessing(false);
  };

  // Keyboard shortcuts (⌘O, ⌘E, ⌘C, ⌘+, ⌘-, ⌘0)
  useEffect(() => {
    const handleKeyDown = (e: KeyboardEvent) => {
      const isCmdOrCtrl = e.metaKey || e.ctrlKey;
      if (!isCmdOrCtrl) return;

      if (e.key === "o" || e.key === "O") {
        e.preventDefault();
        fileInput.current?.click();
      } else if (e.key === "e" || e.key === "E") {
        e.preventDefault();
        if (result && !isProcessing) void exportSvg();
      } else if ((e.key === "c" || e.key === "C") && !window.getSelection()?.toString()) {
        if (result && !isProcessing) {
          e.preventDefault();
          void copySvg();
        }
      } else if (e.key === "=" || e.key === "+") {
        e.preventDefault();
        setZoomIndex((z) => Math.min(4, z + 1));
      } else if (e.key === "-") {
        e.preventDefault();
        setZoomIndex((z) => Math.max(0, z - 1));
      } else if (e.key === "0") {
        e.preventDefault();
        setZoomIndex(0);
      }
    };

    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
  }, [result, isProcessing, source]);

  // Window drag/drop prevention to avoid accidental webview navigation
  useEffect(() => {
    const handleDragOver = (e: DragEvent) => e.preventDefault();
    const handleDrop = (e: DragEvent) => {
      e.preventDefault();
      const file = e.dataTransfer?.files?.[0];
      if (file) void loadFile(file);
    };
    window.addEventListener("dragover", handleDragOver);
    window.addEventListener("drop", handleDrop);
    return () => {
      window.removeEventListener("dragover", handleDragOver);
      window.removeEventListener("drop", handleDrop);
    };
  }, [options]);

  return (
    <div className="app-shell">
      <input
        ref={fileInput}
        hidden
        type="file"
        accept=".png,.jpg,.jpeg,.webp,.bmp,image/png,image/jpeg,image/webp,image/bmp"
        onChange={(e) => { const file = e.target.files?.[0]; if (file) void loadFile(file); e.target.value = ""; }}
      />
      <TopBar
        mode={options.mode}
        hasResult={Boolean(result)}
        isProcessing={isProcessing}
        onModeChange={setProcessingMode}
        onOpen={() => fileInput.current?.click()}
        onRefine={() => source && runVectorization(source, { ...options, mode: "maxPrecision" })}
        onCopySvg={copySvg}
        onExport={() => void exportSvg()}
        onReset={reset}
        onAbout={() => setIsAboutOpen(true)}
      />
      <div className="workbench">
        <ModeRail value={inspectorMode} onChange={setInspectorMode} />
        <Workspace
          source={source}
          result={result}
          isProcessing={isProcessing}
          progressLabel={options.mode === "maxPrecision" ? "Refining geometry…" : "Reconstructing vectors…"}
          inspectorMode={inspectorMode}
          validationPending={isProcessing}
          error={error}
          onOpen={() => fileInput.current?.click()}
          onFile={(file) => void loadFile(file)}
          zoomIndex={zoomIndex}
          onZoomChange={setZoomIndex}
        />
        <Inspector
          options={options}
          result={result}
          validationPending={isProcessing}
          onOptionsChange={updateOptions}
        />
      </div>
      <AboutModal isOpen={isAboutOpen} onClose={() => setIsAboutOpen(false)} />
    </div>
  );
}
