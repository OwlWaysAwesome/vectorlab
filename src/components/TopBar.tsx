import { useState } from "react";
import { Check, Copy, Download, ImagePlus, Info, RefreshCcw, Sparkles } from "lucide-react";
import type { ExportFormat, ProcessingMode } from "../types/vectorization";

interface TopBarProps {
  mode: ProcessingMode;
  hasResult: boolean;
  isProcessing: boolean;
  exportFormat?: ExportFormat;
  onExportFormatChange?: (format: ExportFormat) => void;
  onModeChange: (mode: ProcessingMode) => void;
  onOpen: () => void;
  onRefine: () => void;
  onCopySvg: () => void;
  onExport: () => void;
  onReset: () => void;
  onAbout: () => void;
}

const modes: Array<{ value: ProcessingMode; label: string; description: string }> = [
  { value: "fast", label: "Fast", description: "Fastest conversion for simple graphics" },
  { value: "balanced", label: "Balanced", description: "Recommended. Best balance of clean geometry and fidelity" },
  { value: "maxPrecision", label: "Max Precision", description: "Additional validated candidate search for difficult geometry" },
];

export function TopBar({
  mode,
  hasResult,
  isProcessing,
  exportFormat = "svg",
  onExportFormatChange,
  onModeChange,
  onOpen,
  onRefine,
  onCopySvg,
  onExport,
  onReset,
  onAbout,
}: TopBarProps) {
  const [copied, setCopied] = useState(false);

  const handleCopy = () => {
    onCopySvg();
    setCopied(true);
    setTimeout(() => setCopied(false), 1800);
  };

  return (
    <header className="topbar" data-tauri-drag-region>
      <div className="brand" data-tauri-drag-region onClick={onAbout} role="button" tabIndex={0} title="About VectorLab" onKeyDown={(e) => e.key === "Enter" && onAbout()}>
        <div className="brand-mark" aria-hidden="true"><span /></div>
        <span>VectorLab</span>
        <span className="build-label">V1.0</span>
      </div>
      <div className="topbar-actions">
        <button className="button button-subtle" onClick={onOpen} title="Open image(s) (⌘O / Ctrl+O)">
          <ImagePlus size={15} /> Open image
        </button>
        <div className="segmented" aria-label="Processing mode">
          {modes.map(({ value, label, description }) => (
            <button
              key={value}
              title={description}
              aria-label={`${label}: ${description}`}
              className={mode === value ? "active" : ""}
              onClick={() => onModeChange(value)}
            >
              {label}
            </button>
          ))}
        </div>
        <span className="topbar-divider" />
        <button
          className="button button-subtle"
          disabled={!hasResult || isProcessing}
          onClick={onRefine}
          title="Refine geometry with Max Precision"
        >
          <Sparkles size={15} /> Refine
        </button>
        <button
          className="button button-subtle"
          disabled={!hasResult || isProcessing}
          onClick={handleCopy}
          title="Copy Figma-ready SVG to clipboard (⌘C / Ctrl+C)"
        >
          {copied ? <Check size={15} color="#52c41a" /> : <Copy size={15} />}
          {copied ? "Copied" : "Copy SVG"}
        </button>
        <div className="export-group">
          {onExportFormatChange && (
            <select
              aria-label="Export format"
              className="export-format-select"
              value={exportFormat}
              disabled={!hasResult || isProcessing}
              onChange={(e) => onExportFormatChange(e.target.value as ExportFormat)}
              title="Choose vector export format"
            >
              <option value="svg">SVG</option>
              <option value="pdf">PDF</option>
              <option value="eps">EPS</option>
              <option value="dxf">DXF</option>
            </select>
          )}
          <button
            className="button button-primary"
            disabled={!hasResult || isProcessing}
            onClick={onExport}
            title={`Export ${exportFormat.toUpperCase()} file (⌘E / Ctrl+E)`}
          >
            <Download size={15} /> Export {exportFormat.toUpperCase()}
          </button>
        </div>
        <button
          className="icon-button"
          aria-label="About VectorLab"
          title="About VectorLab"
          onClick={onAbout}
        >
          <Info size={15} />
        </button>
        <button
          className="icon-button"
          aria-label="Reset workspace"
          title="Reset workspace"
          disabled={!hasResult && !isProcessing}
          onClick={onReset}
        >
          <RefreshCcw size={15} />
        </button>
      </div>
    </header>
  );
}

