import { useEffect, useMemo, useRef, useState } from "react";
import { ImagePlus, LoaderCircle, Maximize, Minus, MousePointer2, Plus } from "lucide-react";
import type { DifferenceMode, InspectorMode, SourceImage, VectorizationResult } from "../types/vectorization";
import { svgToUrl } from "../utils/svg";
import { ValidationStatus } from "./ValidationStatus";

interface WorkspaceProps {
  source: SourceImage | null;
  result: VectorizationResult | null;
  isProcessing: boolean;
  progressLabel: string;
  inspectorMode: InspectorMode;
  validationPending: boolean;
  error: string | null;
  onOpen: () => void;
  onFile: (file: File) => void;
  zoomIndex?: number;
  onZoomChange?: (next: number) => void;
}

const ZOOMS = [0.5, 1, 2, 4, 8];

export function Workspace({
  source,
  result,
  isProcessing,
  progressLabel,
  inspectorMode,
  validationPending,
  error,
  onOpen,
  onFile,
  zoomIndex: zoomIndexProp,
  onZoomChange: onZoomChangeProp,
}: WorkspaceProps) {
  const [split, setSplit] = useState(50);
  const [internalZoom, setInternalZoom] = useState(1);
  const zoomIndex = zoomIndexProp ?? internalZoom;
  const setZoom = onZoomChangeProp ?? setInternalZoom;

  const [isDragging, setIsDragging] = useState(false);
  const [differenceMode, setDifferenceMode] = useState<DifferenceMode>("absolute");
  const stageRef = useRef<HTMLDivElement>(null);
  const vectorUrl = useMemo(() => result ? svgToUrl(result.svg) : null, [result]);
  const differenceUrl = useMemo(() => {
    const maps = result?.validation.differenceMaps;
    if (!maps) return null;
    const value = differenceMode === "absolute" ? maps.absolutePngBase64 : differenceMode === "amplified" ? maps.amplifiedPngBase64 : maps.edgePngBase64;
    return `data:image/png;base64,${value}`;
  }, [differenceMode, result]);

  useEffect(() => () => { if (vectorUrl) URL.revokeObjectURL(vectorUrl); }, [vectorUrl]);

  const setSplitFromPointer = (clientX: number) => {
    const rect = stageRef.current?.getBoundingClientRect();
    if (!rect) return;
    setSplit(Math.max(4, Math.min(96, ((clientX - rect.left) / rect.width) * 100)));
  };

  const dropFile = (event: React.DragEvent) => {
    event.preventDefault();
    setIsDragging(false);
    const file = event.dataTransfer.files[0];
    if (file) onFile(file);
  };

  const handleWheel = (e: React.WheelEvent) => {
    if (e.metaKey || e.ctrlKey) {
      e.preventDefault();
      if (e.deltaY < 0) {
        setZoom(Math.min(ZOOMS.length - 1, zoomIndex + 1));
      } else if (e.deltaY > 0) {
        setZoom(Math.max(0, zoomIndex - 1));
      }
    }
  };

  if (!source) {
    return (
      <main className={`workspace empty-workspace ${isDragging ? "dragging" : ""}`} onDragOver={(e) => { e.preventDefault(); setIsDragging(true); }} onDragLeave={() => setIsDragging(false)} onDrop={dropFile}>
        <div className="empty-state">
          <div className="drop-icon"><ImagePlus size={32} /></div>
          <h1>VectorLab</h1>
          <p className="empty-subtitle">Raster → clean editable SVG</p>
          <div className="drop-target-area">
            <span className="drop-instruction">Drop an image here</span>
            <span className="drop-divider">or</span>
            <button className="button button-primary button-large" onClick={onOpen}>Choose Image</button>
          </div>
          <div className="supported-formats-pill">
            <span>Supports PNG · JPEG/JPG · WebP · BMP</span>
          </div>
          <div className="onboarding-flow" aria-label="Quick start guide">
            <div className="onboarding-step"><span className="step-num">1</span><span>Drop image</span></div>
            <span className="onboarding-arrow">→</span>
            <div className="onboarding-step"><span className="step-num">2</span><span>Compare vector</span></div>
            <span className="onboarding-arrow">→</span>
            <div className="onboarding-step"><span className="step-num">3</span><span>Export SVG</span></div>
          </div>
          <div className="privacy-note"><i /> Processed locally on your Mac · Offline by design</div>
        </div>
      </main>
    );
  }

  const zoom = ZOOMS[zoomIndex];
  return (
    <main className={`workspace ${isDragging ? "dragging" : ""}`} onDragOver={(e) => { e.preventDefault(); setIsDragging(true); }} onDragLeave={() => setIsDragging(false)} onDrop={dropFile}>
      <div className="workspace-toolbar">
        <div className="view-tabs"><span className="active">{inspectorMode === "difference" ? "Difference" : "Comparison"}</span><span className="mode-label">{inspectorMode}</span></div>
        <div className="workspace-toolbar-center">
          {inspectorMode === "difference" && (
            <div className="segmented difference-selector" aria-label="Difference visualization">
              {(["absolute", "amplified", "edge"] as DifferenceMode[]).map((mode) => <button key={mode} className={differenceMode === mode ? "active" : ""} onClick={() => setDifferenceMode(mode)}>{mode}</button>)}
            </div>
          )}
          <ValidationStatus pending={validationPending} validation={result?.validation ?? null} compact />
        </div>
        <div className="zoom-controls">
          <button aria-label="Zoom out" disabled={zoomIndex === 0} onClick={() => setZoom(Math.max(0, zoomIndex - 1))} title="Zoom out (⌘-)"><Minus size={14} /></button>
          <span title="Zoom level">{Math.round(zoom * 100)}%</span>
          <button aria-label="Zoom in" disabled={zoomIndex === ZOOMS.length - 1} onClick={() => setZoom(Math.min(ZOOMS.length - 1, zoomIndex + 1))} title="Zoom in (⌘+)"><Plus size={14} /></button>
          <button aria-label="Fit artwork" onClick={() => setZoom(0)} title="Fit to window (⌘0)"><Maximize size={14} /></button>
        </div>
      </div>
      <div className="canvas-area" onWheel={handleWheel}>
        <div className="stage-shell" style={{ transform: `scale(${zoom})` }}>
          <div
            ref={stageRef}
            className={`comparison-stage mode-${inspectorMode}`}
            style={{ aspectRatio: `${source.width} / ${source.height}` }}
            onPointerMove={(e) => { if (e.buttons === 1) setSplitFromPointer(e.clientX); }}
          >
            {inspectorMode !== "difference" && <img className="artwork-image raster-image" src={source.url} alt="Original raster" draggable={false} />}
            {inspectorMode === "difference" && differenceUrl && <img className="artwork-image difference-image" src={differenceUrl} alt={`${differenceMode[0].toUpperCase()}${differenceMode.slice(1)} difference map`} draggable={false} />}
            {inspectorMode === "difference" && !differenceUrl && !isProcessing && <div className="difference-empty">Difference map unavailable</div>}
            {inspectorMode !== "difference" && vectorUrl && (
              <div className="vector-clip" style={{ clipPath: `inset(0 0 0 ${split}%)` }}>
                <img className="artwork-image vector-image" src={vectorUrl} alt="Vector reconstruction" draggable={false} />
              </div>
            )}
            {inspectorMode === "geometry" && result?.semantic && (
              <div className="geometry-overlay" aria-label="Semantic geometry overlay">
                {result.semantic.diagnostics.filter((shape) => shape.bounds).map((shape) => {
                  const bounds = shape.bounds!;
                  const title = `${shape.shapeId}: ${shape.originalGeometry} → ${shape.chosenGeometry}\n${shape.decision}${shape.confidence == null ? "" : `\nConfidence ${(shape.confidence * 100).toFixed(1)}% · RMS ${shape.fitErrorPx?.toFixed(3)} px · nodes ${shape.originalNodes} → ${shape.finalNodes} · local Δ ${shape.localFidelityDelta?.toFixed(4)}%`}`;
                  return <span key={shape.shapeId} className={`geometry-badge geometry-${shape.chosenGeometry.toLowerCase()} ${shape.reconstructed ? "reconstructed" : ""}`} style={{ left: `${((bounds.x + bounds.width / 2) / result.width) * 100}%`, top: `${((bounds.y + bounds.height / 2) / result.height) * 100}%` }} title={title}>{shape.chosenGeometry}</span>;
                })}
              </div>
            )}
            {import.meta.env.DEV && inspectorMode === "geometry" && result?.structure && (
              <svg className="simplification-overlay structure-overlay" viewBox={`0 0 ${result.width} ${result.height}`} aria-label="Structural relation overlay">
                {result.structure.relations.filter((relation) => relation.accepted && relation.axis != null).map((relation, index) => relation.kind === "verticalMirror"
                  ? <line key={index} x1={relation.axis!} y1="0" x2={relation.axis!} y2={result.height} />
                  : <line key={index} x1="0" y1={relation.axis!} x2={result.width} y2={relation.axis!} />)}
              </svg>
            )}
            {import.meta.env.DEV && inspectorMode === "nodes" && result && (result.simplification || result.appearance) && (
              <svg className="simplification-overlay" viewBox={`0 0 ${result.width} ${result.height}`} aria-label="Original and simplified path overlay">
                {result.simplification?.diagnostics.filter((path) => path.simplifiedPathData).map((path) => {
                  const matrix = `matrix(${path.transform.join(" ")})`;
                  return <g key={path.shapeId} transform={matrix}>
                    <path className="debug-original-path" d={path.originalPathData} />
                    <path className="debug-simplified-path" d={path.simplifiedPathData!} />
                    {path.controlHandles.map((handle, index) => <g key={`handle-${index}`}><line x1={handle.anchor.x} y1={handle.anchor.y} x2={handle.control.x} y2={handle.control.y} /><circle className="debug-control" cx={handle.control.x} cy={handle.control.y} r="0.8" /></g>)}
                    {path.anchors.map((anchor, index) => <circle key={`anchor-${index}`} className="debug-anchor" cx={anchor.x} cy={anchor.y} r="1" />)}
                  </g>;
                })}
                {result.appearance?.diagnostics.flatMap((shape) => shape.correspondences.map((sample, index) => <g className="stroke-correspondence" key={`${shape.shapeId}-${index}`}><line x1={sample.outer.x} y1={sample.outer.y} x2={sample.inner.x} y2={sample.inner.y} /><circle cx={sample.center.x} cy={sample.center.y} r="0.8" /></g>))}
              </svg>
            )}
            {inspectorMode !== "difference" && result && (
              <button className="split-handle" style={{ left: `${split}%` }} onPointerDown={(e) => { e.currentTarget.setPointerCapture(e.pointerId); setSplitFromPointer(e.clientX); }} aria-label="Drag comparison split">
                <span><MousePointer2 size={12} /></span>
              </button>
            )}
            <span className="canvas-label label-left">{inspectorMode === "difference" ? differenceMode.toUpperCase() : "ORIGINAL"}</span>
            {inspectorMode !== "difference" && result && <span className="canvas-label label-right">VECTOR</span>}
            {isProcessing && <div className="processing-overlay"><LoaderCircle size={24} /><strong>{progressLabel}</strong><span>Local geometry reconstruction</span></div>}
          </div>
        </div>
      </div>
      {error && <div className="error-toast"><strong>Vectorization failed</strong><span>{error}</span></div>}
      <footer className="workspace-footer">
        <span>{source.file.name}</span>
        <span>{source.width} × {source.height} px</span>
        <span className="footer-spacer" />
        <span className="local-indicator"><i /> Local engine</span>
      </footer>
    </main>
  );
}
