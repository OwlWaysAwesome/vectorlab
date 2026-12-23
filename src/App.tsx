import { invoke, isTauri } from "@tauri-apps/api/core";
import { open, save } from "@tauri-apps/plugin-dialog";
import { useEffect, useMemo, useRef, useState } from "react";
import { AboutModal } from "./components/AboutModal";
import { Inspector } from "./components/Inspector";
import { ModeRail } from "./components/ModeRail";
import { TopBar } from "./components/TopBar";
import { Workspace } from "./components/Workspace";
import {
  DEFAULT_OPTIONS,
  EMPTY_SVG_EDITS,
  type BatchItem,
  type ExportFormat,
  type InspectorMode,
  type ProcessingMode,
  type SourceImage,
  type SvgEdits,
  type VectorizationOptions,
  type VectorizationRequest,
  type VectorizationResult,
} from "./types/vectorization";
import { bytesToBase64, downloadSvg, validateVectorSvg } from "./utils/svg";
import { applySvgEdits, normalizeSvgForFigma } from "./utils/svgEdit";

const ACCEPTED_TYPES = new Set(["image/png", "image/jpeg", "image/webp", "image/bmp"]);
const SLIDER_DEBOUNCE_MS = 180;

const EXPORT_FILTERS: Record<ExportFormat, { name: string; extensions: string[] }> = {
  svg: { name: "Scalable Vector Graphics", extensions: ["svg"] },
  pdf: { name: "Portable Document Format", extensions: ["pdf"] },
  eps: { name: "Encapsulated PostScript", extensions: ["eps"] },
  dxf: { name: "AutoCAD DXF", extensions: ["dxf"] },
};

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
  if (/superseded by a newer request/i.test(message)) {
    return "";
  }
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

function isSupportedImageFile(file: File): boolean {
  return ACCEPTED_TYPES.has(file.type) || /\.(png|jpe?g|webp|bmp)$/i.test(file.name);
}

async function decodeSourceImage(file: File): Promise<SourceImage> {
  if (!isSupportedImageFile(file)) {
    throw new Error("Choose a PNG, JPEG, WebP, or BMP image.");
  }
  if (file.size > 64 * 1024 * 1024) {
    throw new Error("VectorLab accepts images up to 64 MB.");
  }
  const url = URL.createObjectURL(file);
  try {
    const [buffer, dimensions] = await Promise.all([file.arrayBuffer(), readDimensions(url)]);
    return {
      file,
      url,
      bytesBase64: bytesToBase64(new Uint8Array(buffer)),
      ...dimensions,
    };
  } catch (cause) {
    URL.revokeObjectURL(url);
    throw cause;
  }
}

export default function App() {
  const [batchItems, setBatchItems] = useState<BatchItem[]>([]);
  const [activeBatchId, setActiveBatchId] = useState<string | null>(null);
  const [options, setOptions] = useState<VectorizationOptions>(DEFAULT_OPTIONS);
  const [inspectorMode, setInspectorMode] = useState<InspectorMode>("artwork");
  const [exportFormat, setExportFormat] = useState<ExportFormat>("svg");
  const [svgEdits, setSvgEdits] = useState<SvgEdits>(EMPTY_SVG_EDITS);
  const [editHistory, setEditHistory] = useState<SvgEdits[]>([]);
  const [zoomIndex, setZoomIndex] = useState(1);
  const [isAboutOpen, setIsAboutOpen] = useState(false);
  const [globalError, setGlobalError] = useState<string | null>(null);
  const fileInput = useRef<HTMLInputElement>(null);
  const requestVersion = useRef(0);
  const debounceTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const batchItemsRef = useRef<BatchItem[]>([]);
  const optionsRef = useRef<VectorizationOptions>(options);

  batchItemsRef.current = batchItems;
  optionsRef.current = options;

  const activeItem = batchItems.find((item) => item.id === activeBatchId) ?? batchItems[0] ?? null;
  const source = activeItem?.source ?? null;
  const result = activeItem?.result ?? null;
  const isProcessing = activeItem?.status === "processing" || activeItem?.status === "queued";
  const error = globalError ?? activeItem?.error ?? null;

  const effectiveSvg = useMemo(
    () => (result ? applySvgEdits(result.svg, svgEdits) : null),
    [result?.svg, svgEdits],
  );

  const pushSvgEdits = (next: SvgEdits) => {
    setEditHistory((prev) => [...prev.slice(-19), svgEdits]);
    setSvgEdits(next);
  };

  const undoSvgEdit = () => {
    setEditHistory((prev) => {
      if (prev.length === 0) return prev;
      const previous = prev[prev.length - 1];
      setSvgEdits(previous);
      return prev.slice(0, -1);
    });
  };

  const resetSvgEdits = () => {
    setEditHistory([]);
    setSvgEdits(EMPTY_SVG_EDITS);
  };

  const toggleShapeHidden = (shapeId: string) => {
    const exists = svgEdits.hiddenShapeIds.includes(shapeId);
    const hiddenShapeIds = exists
      ? svgEdits.hiddenShapeIds.filter((id) => id !== shapeId)
      : [...svgEdits.hiddenShapeIds, shapeId];
    pushSvgEdits({ ...svgEdits, hiddenShapeIds });
  };

  useEffect(() => {
    document.documentElement.classList.toggle("tauri", isTauri());
    return () => document.documentElement.classList.remove("tauri");
  }, []);

  useEffect(() => () => {
    if (debounceTimer.current) clearTimeout(debounceTimer.current);
    for (const item of batchItemsRef.current) {
      URL.revokeObjectURL(item.source.url);
    }
  }, []);

  useEffect(() => {
    resetSvgEdits();
  }, [activeItem?.id, result?.svg]);

  const vectorizeSingleItem = async (
    itemId: string,
    image: SourceImage,
    nextOptions: VectorizationOptions,
    expectedVersion: number,
  ) => {
    setBatchItems((prev) => prev.map((item) => (
      item.id === itemId ? { ...item, status: "processing", error: null } : item
    )));
    try {
      if (!isTauri()) {
        throw new Error("The local Rust engine runs inside the VectorLab desktop app. Start it with npm run tauri dev.");
      }
      const request: VectorizationRequest = {
        filename: image.file.name,
        bytesBase64: image.bytesBase64,
        bytes: image.bytesBase64 ? undefined : image.bytes,
        options: nextOptions,
      };
      const nextResult = await invoke<VectorizationResult>("vectorize_image", { request });
      const validation = validateVectorSvg(nextResult.svg);
      if (!validation.valid) throw new Error(`Unsafe SVG rejected: ${validation.reason}`);
      if (expectedVersion !== requestVersion.current) return;
      setBatchItems((prev) => prev.map((item) => (
        item.id === itemId ? { ...item, result: nextResult, status: "done", error: null } : item
      )));
    } catch (cause) {
      if (expectedVersion !== requestVersion.current) return;
      const formatted = formatUserError(cause);
      if (!formatted) return;
      setBatchItems((prev) => prev.map((item) => (
        item.id === itemId ? { ...item, status: "error", error: formatted } : item
      )));
    }
  };

  const runItemNow = (item: BatchItem, nextOptions: VectorizationOptions) => {
    if (debounceTimer.current) {
      clearTimeout(debounceTimer.current);
      debounceTimer.current = null;
    }
    const version = ++requestVersion.current;
    setGlobalError(null);
    void vectorizeSingleItem(item.id, item.source, nextOptions, version);
  };

  const loadFiles = async (files: File[]) => {
    if (files.length === 0) return;
    if (debounceTimer.current) {
      clearTimeout(debounceTimer.current);
      debounceTimer.current = null;
    }
    setGlobalError(null);
    const decoded: BatchItem[] = [];
    const errors: string[] = [];
    for (const file of files) {
      try {
        const image = await decodeSourceImage(file);
        decoded.push({
          id: `${Date.now()}-${Math.random().toString(36).slice(2, 8)}`,
          source: image,
          result: null,
          status: "queued",
          error: null,
        });
      } catch (cause) {
        errors.push(`${file.name}: ${formatUserError(cause)}`);
      }
    }
    if (decoded.length === 0) {
      if (errors.length > 0) setGlobalError(errors[0]);
      return;
    }
    if (errors.length > 0) {
      setGlobalError(`Skipped ${errors.length} file(s): ${errors[0]}`);
    }

    const replacingSingle = files.length === 1 && batchItemsRef.current.length <= 1;
    if (replacingSingle) {
      for (const old of batchItemsRef.current) {
        URL.revokeObjectURL(old.source.url);
      }
      setBatchItems(decoded);
    } else {
      setBatchItems((prev) => [...prev, ...decoded]);
    }
    setActiveBatchId(decoded[0].id);

    const version = ++requestVersion.current;
    const currentOptions = optionsRef.current;
    for (const item of decoded) {
      if (version !== requestVersion.current) break;
      await vectorizeSingleItem(item.id, item.source, currentOptions, version);
    }
  };

  const loadFile = (file: File) => loadFiles([file]);

  const setProcessingMode = (mode: ProcessingMode) => {
    const next = { ...options, mode };
    setOptions(next);
    if (activeItem) runItemNow(activeItem, next);
  };

  const updateOptions = (next: VectorizationOptions) => {
    setOptions(next);
    if (!activeItem) return;
    if (debounceTimer.current) clearTimeout(debounceTimer.current);
    const targetItem = activeItem;
    debounceTimer.current = setTimeout(() => {
      debounceTimer.current = null;
      runItemNow(targetItem, next);
    }, SLIDER_DEBOUNCE_MS);
  };

  const copySvg = async () => {
    if (!effectiveSvg) return;
    try {
      await navigator.clipboard.writeText(normalizeSvgForFigma(effectiveSvg));
    } catch {
      setGlobalError("Failed to copy SVG to clipboard.");
    }
  };

  const exportVector = async () => {
    if (!effectiveSvg || !source) return;
    const normalized = normalizeSvgForFigma(effectiveSvg);
    const validation = validateVectorSvg(normalized);
    if (!validation.valid) { setGlobalError(validation.reason ?? "SVG validation failed"); return; }
    if (!isTauri()) {
      if (exportFormat !== "svg") {
        setGlobalError(`${exportFormat.toUpperCase()} export requires the local desktop engine.`);
        return;
      }
      downloadSvg(normalized, source.file.name);
      return;
    }
    const filter = EXPORT_FILTERS[exportFormat];
    const path = await save({
      defaultPath: `${source.file.name.replace(/\.[^.]+$/, "")}.${exportFormat}`,
      filters: [filter],
    });
    if (!path) return;
    try {
      if (exportFormat === "svg") {
        await invoke("export_svg", { path, svg: normalized });
      } else {
        await invoke("export_vector", { path, svg: normalized, format: exportFormat });
      }
    } catch (cause) {
      setGlobalError(formatUserError(cause));
    }
  };

  const exportAllSvgs = async () => {
    const ready = batchItems.filter((item): item is BatchItem & { result: VectorizationResult } => (
      item.status === "done" && item.result !== null && validateVectorSvg(item.result.svg).valid
    ));
    if (ready.length === 0) return;
    if (!isTauri()) {
      for (const item of ready) {
        const svgOut = item.id === activeItem?.id && effectiveSvg ? normalizeSvgForFigma(effectiveSvg) : item.result.svg;
        downloadSvg(svgOut, item.source.file.name);
      }
      return;
    }
    const selected = await open({ directory: true, multiple: false, title: "Choose folder to export SVGs" });
    if (typeof selected !== "string" || !selected) return;
    try {
      await invoke("export_svg_batch", {
        directory: selected,
        items: ready.map((item) => ({
          filename: item.source.file.name,
          svg: item.id === activeItem?.id && effectiveSvg ? normalizeSvgForFigma(effectiveSvg) : item.result.svg,
        })),
      });
    } catch (cause) {
      setGlobalError(formatUserError(cause));
    }
  };

  const removeBatchItem = (id: string) => {
    const removed = batchItems.find((item) => item.id === id);
    if (removed) URL.revokeObjectURL(removed.source.url);
    const remaining = batchItems.filter((item) => item.id !== id);
    setBatchItems(remaining);
    if (activeBatchId === id) {
      setActiveBatchId(remaining[0]?.id ?? null);
    }
  };

  const reset = () => {
    if (debounceTimer.current) {
      clearTimeout(debounceTimer.current);
      debounceTimer.current = null;
    }
    requestVersion.current++;
    for (const item of batchItems) {
      URL.revokeObjectURL(item.source.url);
    }
    setBatchItems([]);
    setActiveBatchId(null);
    setGlobalError(null);
    resetSvgEdits();
  };

  // Keyboard shortcuts (⌘O, ⌘E, ⌘C, ⌘Z, ⌘+, ⌘-, ⌘0)
  useEffect(() => {
    const handleKeyDown = (e: KeyboardEvent) => {
      const isCmdOrCtrl = e.metaKey || e.ctrlKey;
      if (!isCmdOrCtrl) return;

      if (e.key === "o" || e.key === "O") {
        e.preventDefault();
        fileInput.current?.click();
      } else if (e.key === "e" || e.key === "E") {
        e.preventDefault();
        if (effectiveSvg && !isProcessing) void exportVector();
      } else if ((e.key === "c" || e.key === "C") && !window.getSelection()?.toString()) {
        if (effectiveSvg && !isProcessing) {
          e.preventDefault();
          void copySvg();
        }
      } else if ((e.key === "z" || e.key === "Z") && !e.shiftKey && editHistory.length > 0) {
        e.preventDefault();
        undoSvgEdit();
      } else if (e.key === "=" || e.key === "+") {
        e.preventDefault();
        setZoomIndex((z) => Math.min(4, z + 1));
      } else if (e.key === "-") {
        e.preventDefault();
        setZoomIndex((z) => Math.max(0, z - 1));
      } else if (e.key === "0") {
        e.preventDefault();
        setZoomIndex(1);
      }
    };

    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
  }, [effectiveSvg, isProcessing, source, exportFormat, editHistory.length]);

  // Clipboard paste (⌘V / Ctrl+V) for screenshots and copied images
  useEffect(() => {
    const handlePaste = (e: ClipboardEvent) => {
      const items = Array.from(e.clipboardData?.items ?? []);
      const files: File[] = [];
      for (const item of items) {
        if (item.kind === "file" && item.type.startsWith("image/")) {
          const blob = item.getAsFile();
          if (blob) {
            const ext = blob.type.split("/")[1]?.replace("jpeg", "jpg") || "png";
            const named = blob.name ? blob : new File([blob], `pasted-image.${ext}`, { type: blob.type });
            files.push(named);
          }
        }
      }
      if (files.length > 0) {
        e.preventDefault();
        void loadFiles(files);
      }
    };
    window.addEventListener("paste", handlePaste);
    return () => window.removeEventListener("paste", handlePaste);
  }, []);

  // Window drag/drop prevention to avoid accidental webview navigation
  useEffect(() => {
    const handleDragOver = (e: DragEvent) => e.preventDefault();
    const handleDrop = (e: DragEvent) => {
      e.preventDefault();
      const files = Array.from(e.dataTransfer?.files ?? []);
      if (files.length > 0) void loadFiles(files);
    };
    window.addEventListener("dragover", handleDragOver);
    window.addEventListener("drop", handleDrop);
    return () => {
      window.removeEventListener("dragover", handleDragOver);
      window.removeEventListener("drop", handleDrop);
    };
  }, []);

  return (
    <div className="app-shell">
      <input
        ref={fileInput}
        hidden
        multiple
        type="file"
        accept=".png,.jpg,.jpeg,.webp,.bmp,image/png,image/jpeg,image/webp,image/bmp"
        onChange={(e) => {
          const files = Array.from(e.target.files ?? []);
          if (files.length > 0) void loadFiles(files);
          e.target.value = "";
        }}
      />
      <TopBar
        mode={options.mode}
        hasResult={Boolean(result)}
        isProcessing={isProcessing}
        exportFormat={exportFormat}
        onExportFormatChange={setExportFormat}
        onModeChange={setProcessingMode}
        onOpen={() => fileInput.current?.click()}
        onRefine={() => {
          if (!activeItem) return;
          const next: VectorizationOptions = { ...options, mode: "maxPrecision" };
          setOptions(next);
          runItemNow(activeItem, next);
        }}
        onCopySvg={copySvg}
        onExport={() => void exportVector()}
        onReset={reset}
        onAbout={() => setIsAboutOpen(true)}
      />
      <div className="workbench">
        <ModeRail value={inspectorMode} onChange={setInspectorMode} />
        <Workspace
          source={source}
          result={result}
          displaySvg={effectiveSvg}
          hiddenShapeIds={svgEdits.hiddenShapeIds}
          onToggleShapeHidden={toggleShapeHidden}
          isProcessing={isProcessing}
          progressLabel={options.mode === "maxPrecision" ? "Refining geometry…" : "Reconstructing vectors…"}
          inspectorMode={inspectorMode}
          validationPending={isProcessing}
          error={error}
          onOpen={() => fileInput.current?.click()}
          onFile={(file) => void loadFile(file)}
          onFiles={(files) => void loadFiles(files)}
          zoomIndex={zoomIndex}
          onZoomChange={setZoomIndex}
          batchItems={batchItems}
          activeBatchId={activeItem?.id ?? null}
          onSelectBatchItem={(id) => {
            setActiveBatchId(id);
            setGlobalError(null);
          }}
          onRemoveBatchItem={removeBatchItem}
          onExportAll={() => void exportAllSvgs()}
        />
        <Inspector
          options={options}
          result={result}
          validationPending={isProcessing}
          onOptionsChange={updateOptions}
          svgEdits={svgEdits}
          onSvgEditsChange={pushSvgEdits}
          canUndoEdit={editHistory.length > 0}
          onUndoEdit={undoSvgEdit}
          onResetEdits={resetSvgEdits}
        />
      </div>
      <AboutModal isOpen={isAboutOpen} onClose={() => setIsAboutOpen(false)} />
    </div>
  );
}
