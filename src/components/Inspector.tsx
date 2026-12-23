import { useMemo, useState } from "react";
import { ChevronDown, Eye, EyeOff, Info, RotateCcw, Undo2 } from "lucide-react";
import { EMPTY_SVG_EDITS, type Preset, type SvgEdits, type SymmetryMode, type VectorizationOptions, type VectorizationResult } from "../types/vectorization";
import { formatBytes } from "../utils/svg";
import { extractPalette, hasActiveSvgEdits } from "../utils/svgEdit";
import { ValidationStatus } from "./ValidationStatus";

interface InspectorProps {
  options: VectorizationOptions;
  result: VectorizationResult | null;
  validationPending: boolean;
  onOptionsChange: (next: VectorizationOptions) => void;
  svgEdits?: SvgEdits;
  onSvgEditsChange?: (next: SvgEdits) => void;
  canUndoEdit?: boolean;
  onUndoEdit?: () => void;
  onResetEdits?: () => void;
}

const presets: Array<{ value: Preset; label: string }> = [
  { value: "auto", label: "Auto" }, { value: "logo", label: "Logo" }, { value: "illustration", label: "Illustration" },
  { value: "lineArt", label: "Line art" }, { value: "detailed", label: "Detailed" },
];

const MAX_COLOR_CAPS: Array<{ value: number | null; label: string }> = [
  { value: null, label: "Auto" },
  { value: 2, label: "2" },
  { value: 4, label: "4" },
  { value: 8, label: "8" },
  { value: 16, label: "16" },
];

function Slider({ label, value, min, max, onChange }: { label: string; value: number; min: number; max: number; onChange: (value: number) => void }) {
  const fill = ((value - min) / (max - min)) * 100;
  return (
    <label className="slider-row">
      <span><span>{label}</span><output>{value}</output></span>
      <input type="range" min={min} max={max} value={value} style={{ "--fill": `${fill}%` } as React.CSSProperties} onChange={(e) => onChange(Number(e.target.value))} />
    </label>
  );
}

export function Inspector({
  options,
  result,
  validationPending,
  onOptionsChange,
  svgEdits = EMPTY_SVG_EDITS,
  onSvgEditsChange,
  canUndoEdit = false,
  onUndoEdit,
  onResetEdits,
}: InspectorProps) {
  const [devMode, setDevMode] = useState(import.meta.env.MODE === "test");
  const patch = (change: Partial<VectorizationOptions>) => onOptionsChange({ ...options, ...change });
  const primitiveSummary = result ? Object.entries(result.primitiveTypes).map(([kind, count]) => `${count} ${kind}`).join(" · ") : "—";
  const palette = useMemo(() => (result ? extractPalette(result.svg) : []), [result?.svg]);
  const editsActive = hasActiveSvgEdits(svgEdits);

  const toggleHideColor = (hex: string) => {
    if (!onSvgEditsChange) return;
    const lower = hex.toLowerCase();
    const exists = svgEdits.hiddenColors.includes(lower);
    const hiddenColors = exists
      ? svgEdits.hiddenColors.filter((c) => c !== lower)
      : [...svgEdits.hiddenColors, lower];
    onSvgEditsChange({ ...svgEdits, hiddenColors });
  };

  const recolorSwatch = (fromHex: string, toHex: string) => {
    if (!onSvgEditsChange) return;
    onSvgEditsChange({
      ...svgEdits,
      colorMap: { ...svgEdits.colorMap, [fromHex.toLowerCase()]: toHex.toLowerCase() },
    });
  };

  return (
    <aside className="inspector">
      <div className="inspector-header"><span>Vector settings</span><button aria-label="Vector settings help" title="Local reconstruction settings"><Info size={14} /></button></div>
      <section className="control-section">
        <h3>Preset</h3>
        <div className="select-wrap">
          <select value={options.preset} onChange={(e) => patch({ preset: e.target.value as Preset })} title="Reconstruction preset">
            {presets.map((preset) => <option key={preset.value} value={preset.value}>{preset.label}</option>)}
          </select>
          <ChevronDown size={14} />
        </div>
        {result && <p className="hint">Detected: <strong>{result.detectedPreset.replace("lineArt", "Line art")}</strong></p>}
      </section>
      <section className="control-section">
        <h3>Color</h3>
        <Slider label="Color precision" value={options.colorPrecision} min={1} max={8} onChange={(value) => patch({ colorPrecision: value })} />
        <label className="toggle-row" title="Layered foreground shapes over background"><span>Layered colors</span><input type="checkbox" checked={options.hierarchical} onChange={(e) => patch({ hierarchical: e.target.checked })} /><i /></label>
        <div className="field-label" title="Known background treatment">Background</div>
        <div className="select-wrap">
          <select aria-label="Background" value={options.background.mode} onChange={(e) => patch({ background: { ...options.background, mode: e.target.value as VectorizationOptions["background"]["mode"] } })} title="Select background handling mode">
            <option value="auto">Auto</option><option value="transparent">Transparent</option><option value="white">White</option><option value="black">Black</option><option value="custom">Custom</option>
          </select>
          <ChevronDown size={14} />
        </div>
        {options.background.mode === "custom" && <input aria-label="Custom background color" type="color" value={options.background.color ?? "#ffffff"} onChange={(e) => patch({ background: { mode: "custom", color: e.target.value } })} />}
      </section>
      {result && onSvgEditsChange && (
        <section className="control-section palette-section" aria-label="Palette and cleanup">
          <div className="section-title">
            <h3>Palette & cleanup</h3>
            {editsActive && (
              <div className="palette-actions">
                {canUndoEdit && onUndoEdit && (
                  <button className="palette-action-btn" onClick={onUndoEdit} title="Undo last edit" aria-label="Undo edit"><Undo2 size={12} /></button>
                )}
                {onResetEdits && (
                  <button className="palette-action-btn" onClick={onResetEdits} title="Reset palette and shape edits" aria-label="Reset edits"><RotateCcw size={12} /></button>
                )}
              </div>
            )}
          </div>
          <div className="field-label">Max colors</div>
          <div className="segmented inspector-segmented">
            {MAX_COLOR_CAPS.map((cap) => (
              <button
                key={cap.label}
                className={svgEdits.maxColors === cap.value ? "active" : ""}
                onClick={() => onSvgEditsChange({ ...svgEdits, maxColors: cap.value })}
              >
                {cap.label}
              </button>
            ))}
          </div>
          {palette.length > 0 && (
            <div className="palette-list">
              {palette.slice(0, 12).map((swatch) => {
                const currentColor = svgEdits.colorMap[swatch.color] ?? swatch.color;
                const isHidden = svgEdits.hiddenColors.includes(swatch.color);
                return (
                  <div key={swatch.color} className={`palette-row ${isHidden ? "is-hidden" : ""}`}>
                    <label className="palette-swatch-picker" title={`Recolor ${swatch.color}`}>
                      <span className="palette-dot" style={{ background: currentColor }} />
                      <input
                        type="color"
                        aria-label={`Recolor ${swatch.color}`}
                        value={currentColor}
                        onChange={(e) => recolorSwatch(swatch.color, e.target.value)}
                      />
                    </label>
                    <span className="palette-hex">{currentColor}</span>
                    <span className="palette-count">{swatch.count}</span>
                    <button
                      className="palette-toggle-btn"
                      aria-label={isHidden ? `Show color ${swatch.color}` : `Hide color ${swatch.color}`}
                      title={isHidden ? "Restore color" : "Hide shapes with this color"}
                      onClick={() => toggleHideColor(swatch.color)}
                    >
                      {isHidden ? <EyeOff size={12} /> : <Eye size={12} />}
                    </button>
                  </div>
                );
              })}
            </div>
          )}
          {svgEdits.hiddenShapeIds.length > 0 && (
            <p className="hint">{svgEdits.hiddenShapeIds.length} shape(s) hidden · click in Geometry/Regions to toggle</p>
          )}
        </section>
      )}
      <section className="control-section">
        <h3>Geometry</h3>
        <Slider label="Corner preservation" value={options.cornerThreshold} min={0} max={180} onChange={(value) => patch({ cornerThreshold: value })} />
        <details className="details-accordion">
          <summary><span>Advanced Structure</span></summary>
          <div className="accordion-body">
            <div className="field-label" title="Enforce mirror or rotational symmetry relations">Symmetry</div>
            <div className="segmented inspector-segmented">
              {(["off", "conservative", "strong"] as SymmetryMode[]).map((value) => (
                <button key={value} className={options.structure.symmetry === value ? "active" : ""} onClick={() => patch({ structure: { ...options.structure, symmetry: value } })}>{value === "conservative" ? "Conserve" : value}</button>
              ))}
            </div>
            <label className="toggle-row" title="Align tangent edges and shared boundaries"><span>Shared geometry</span><input aria-label="Shared geometry" type="checkbox" checked={options.structure.sharedGeometry} onChange={(e) => patch({ structure: { ...options.structure, sharedGeometry: e.target.checked } })} /><i /></label>
            <label className="toggle-row" title="Snap near-collinear features and centers"><span>Alignment</span><input aria-label="Alignment" type="checkbox" checked={options.structure.alignment} onChange={(e) => patch({ structure: { ...options.structure, alignment: e.target.checked } })} /><i /></label>
          </div>
        </details>
      </section>
      <section className="control-section">
        <h3>Curves & detail</h3>
        <Slider label="Curve fit" value={Math.round(10 - options.lengthThreshold)} min={1} max={9} onChange={(value) => patch({ lengthThreshold: 10 - value })} />
        <Slider label="Speckle removal" value={options.filterSpeckle} min={0} max={32} onChange={(value) => patch({ filterSpeckle: value })} />
        <Slider label="SVG precision" value={options.pathPrecision} min={0} max={4} onChange={(value) => patch({ pathPrecision: value })} />
      </section>
      <section className="stats-section">
        <div className="section-title"><h3>Document</h3>{result && <span className="status-pill">VECTOR</span>}</div>
        <ValidationStatus pending={validationPending} validation={result?.validation ?? null} />
        <dl>
          <div><dt>Dimensions</dt><dd>{result ? `${result.width} × ${result.height}` : "—"}</dd></div>
          <div><dt>Shapes</dt><dd>{result?.shapeCount ?? "—"}</dd></div>
          <div><dt>Nodes</dt><dd>{result?.nodeCount ?? "—"}</dd></div>
          <div><dt>Colors</dt><dd>{result?.colorCount ?? "—"}</dd></div>
          <div><dt>SVG</dt><dd>{result ? formatBytes(result.svgBytes) : "—"}</dd></div>
        </dl>
        <details className="details-accordion">
          <summary><span>Technical Stats</span></summary>
          <dl className="accordion-dl">
            <div><dt>Path commands</dt><dd>{result?.pathCommandCount ?? "—"}</dd></div>
            <div><dt>Geometry</dt><dd className="primitive-summary">{primitiveSummary}</dd></div>
            <div><dt>Fills</dt><dd>{result?.fillCount ?? "—"}</dd></div>
            <div><dt>Strokes</dt><dd>{result?.strokeCount ?? "—"}</dd></div>
            <div><dt>Opacity</dt><dd>{result ? (result.hasOpacity ? "Yes" : "No") : "—"}</dd></div>
            <div><dt>Processing</dt><dd>{result ? `${result.processingTimeMs} ms` : "—"}</dd></div>
          </dl>
        </details>
      </section>
      <section className="control-section dev-mode-header">
        <label className="toggle-row" title="Toggle detailed diagnostic and internal pipeline data">
          <span>Pipeline Diagnostics</span>
          <input type="checkbox" checked={devMode} onChange={(e) => setDevMode(e.target.checked)} />
          <i />
        </label>
      </section>
      {devMode && (
        <div className="developer-diagnostics-container">
      {result?.validation && (
        <section className="stats-section validation-debug">
          <div className="section-title"><h3>Validation debug</h3>{result.validation.cacheHit && <span className="status-pill">CACHE</span>}</div>
          <dl>
            <div><dt>Render</dt><dd>{result.validation.rasterizationTimeMs} ms</dd></div>
            <div><dt>Metrics</dt><dd>{result.validation.metricsTimeMs} ms</dd></div>
            <div><dt>Difference</dt><dd>{result.validation.differenceTimeMs} ms</dd></div>
            <div><dt>Pixel MAE</dt><dd>{result.validation.meanAbsolutePixelError.toFixed(5)}</dd></div>
            <div><dt>Perceptual</dt><dd>{result.validation.perceptualColorError.toFixed(5)}</dd></div>
            <div><dt>Alpha</dt><dd>{result.validation.alphaError.toFixed(5)}</dd></div>
            <div><dt>Edge</dt><dd>{result.validation.edgeError.toFixed(5)}</dd></div>
          </dl>
        </section>
      )}
      {result?.semantic && (
        <section className="stats-section semantic-debug">
          <div className="section-title"><h3>Semantic geometry</h3><span className="status-pill">{result.semantic.replacedShapes} REBUILT</span></div>
          <dl>
            <div><dt>Analysis</dt><dd>{result.semantic.analysisTimeMs.toFixed(2)} ms</dd></div>
            <div><dt>Candidate raster</dt><dd>{result.semantic.candidateValidationTimeMs.toFixed(2)} ms</dd></div>
            <div><dt>Nodes</dt><dd>{result.semantic.beforeNodeCount} → {result.semantic.afterNodeCount}</dd></div>
            <div><dt>Analysis cache</dt><dd>{result.semantic.cacheHits} hits</dd></div>
          </dl>
          <div className="semantic-decisions">
            {result.semantic.diagnostics.map((shape) => (
              <details key={shape.shapeId}>
                <summary><span>{shape.shapeId}</span><strong>{shape.chosenGeometry}</strong></summary>
                <p>{shape.decision}</p>
                {shape.reconstructed && <p>Confidence {((shape.confidence ?? 0) * 100).toFixed(1)}% · RMS {shape.fitErrorPx?.toFixed(3)} px · nodes {shape.originalNodes} → {shape.finalNodes}</p>}
              </details>
            ))}
          </div>
        </section>
      )}
      {result?.structure && (
        <section className="stats-section semantic-debug">
          <div className="section-title"><h3>Structural intent</h3><span className="status-pill">{result.structure.relationsAccepted} ACCEPT</span></div>
          <dl><div><dt>Discovery</dt><dd>{result.structure.discoveryTimeMs.toFixed(2)} ms</dd></div><div><dt>Matching</dt><dd>{result.structure.geometryMatchingTimeMs.toFixed(2)} ms</dd></div><div><dt>Joint fitting</dt><dd>{result.structure.jointFittingTimeMs.toFixed(2)} ms</dd></div><div><dt>Raster gates</dt><dd>{result.structure.rasterValidationTimeMs.toFixed(2)} ms</dd></div></dl>
          <div className="semantic-decisions">{result.structure.relations.map((relation, index) => <details key={`${relation.kind}-${index}`}><summary><span>{relation.kind}</span><strong>{relation.accepted ? "ACCEPT" : "RETAIN"}</strong></summary><p>{relation.reason}</p><p>Shapes {relation.memberShapes.join(", ")} · confidence {(relation.confidence * 100).toFixed(1)}% · RMS {relation.geometricError.toFixed(3)} px · raster {relation.rasterDelta >= 0 ? "+" : ""}{relation.rasterDelta.toFixed(4)}</p></details>)}</div>
        </section>
      )}
      {result?.lowResolution && (
        <section className="stats-section semantic-debug">
          <div className="section-title"><h3>Low-resolution analysis</h3><span className="status-pill">{result.lowResolution.accepted ? "ACCEPT" : "RETAIN"}</span></div>
          <dl><div><dt>Raster</dt><dd>{result.lowResolution.rasterWidth} × {result.lowResolution.rasterHeight}</dd></div><div><dt>Apparent source</dt><dd>{result.lowResolution.apparentWidth} × {result.lowResolution.apparentHeight}</dd></div><div><dt>Pixel scale</dt><dd>{result.lowResolution.apparentPixelScale}×</dd></div><div><dt>Degradation</dt><dd>{result.lowResolution.degradationClass}</dd></div><div><dt>Confidence</dt><dd>{(result.lowResolution.confidence * 100).toFixed(1)}%</dd></div><div><dt>Fidelity</dt><dd>{result.lowResolution.baselineFidelity.toFixed(3)} → {result.lowResolution.candidateFidelity.toFixed(3)}</dd></div><div><dt>Classification</dt><dd>{result.lowResolution.classificationTimeMs.toFixed(2)} ms</dd></div><div><dt>Grid analysis</dt><dd>{result.lowResolution.sourceGridTimeMs.toFixed(2)} ms</dd></div><div><dt>Edges</dt><dd>{result.lowResolution.edgeExtractionTimeMs.toFixed(2)} ms</dd></div><div><dt>Primitive fitting</dt><dd>{result.lowResolution.primitiveFittingTimeMs.toFixed(2)} ms</dd></div><div><dt>Validation</dt><dd>{result.lowResolution.validationTimeMs.toFixed(2)} ms</dd></div></dl>
          <div className="semantic-decisions"><p>{result.lowResolution.reason}</p>{result.lowResolution.primitives.map((primitive) => <details key={primitive.shapeId}><summary><span>{primitive.shapeId}</span><strong>{primitive.kind}</strong></summary><p>{primitive.observedEdgeSamples} edge samples · coverage {(primitive.coverage * 100).toFixed(1)}% · RMS {primitive.fitRmsPx.toFixed(3)} px · uncertainty ±{primitive.uncertaintyPx.toFixed(3)} px · confidence {(primitive.confidence * 100).toFixed(1)}%</p></details>)}{result.lowResolution.freeforms.map((shape) => <details key={shape.shapeId}><summary><span>{shape.shapeId}</span><strong>{shape.accepted ? "STABILIZED" : "RETAIN"}</strong></summary><p>{shape.reason}</p><p>Topology {shape.components} component / {shape.holes} holes · stability {(shape.featureStability * 100).toFixed(1)}% · corners {shape.cornersProtected} · cusps {shape.cuspsProtected}</p><p>Boundary RMS {shape.boundaryRmsPx.toFixed(3)} px · max {shape.maximumDeviationPx.toFixed(3)} px · nodes {shape.originalNodes} → {shape.stabilizedNodes}</p><p>Simplifier: {shape.simplificationReason || "No eligible path rewrite"}</p><p>Coverage {shape.coverageTimeMs.toFixed(2)} ms · distance {shape.distanceFieldTimeMs.toFixed(2)} ms · contour {shape.contourTimeMs.toFixed(2)} ms · stabilize {shape.contourStabilizationTimeMs.toFixed(2)} ms · raster {shape.maskRasterizationTimeMs.toFixed(2)} ms · trace {shape.geometryTraceTimeMs.toFixed(2)} ms · simplify {shape.simplificationTimeMs.toFixed(2)} ms · persistence {shape.persistenceTimeMs.toFixed(2)} ms</p></details>)}</div>
        </section>
      )}
      {result?.adaptiveRefinement && (
        <section className="stats-section semantic-debug">
          <div className="section-title"><h3>Adaptive refinement</h3><span className="status-pill">{result.adaptiveRefinement.acceptedChanges} ACCEPT</span></div>
          <dl>
            <div><dt>Fidelity</dt><dd>{result.adaptiveRefinement.initialFidelity.toFixed(4)} → {result.adaptiveRefinement.finalFidelity.toFixed(4)}</dd></div>
            <div><dt>Rounds</dt><dd>{result.adaptiveRefinement.rounds}</dd></div>
            <div><dt>Regions</dt><dd>{result.adaptiveRefinement.regionsExamined} / {result.adaptiveRefinement.errorRegions}</dd></div>
            <div><dt>Candidates</dt><dd>{result.adaptiveRefinement.candidatesRendered}</dd></div>
            <div><dt>Cache hits</dt><dd>{result.adaptiveRefinement.cacheHits}</dd></div>
            <div><dt>Path / low-res</dt><dd>{result.adaptiveRefinement.additionalBezierInvocations} / {result.adaptiveRefinement.additionalLowresInvocations}</dd></div>
            <div><dt>Group retries</dt><dd>{result.adaptiveRefinement.structuralGroupRenders} structure · {result.adaptiveRefinement.compositingRetries} composite</dd></div>
            <div><dt>Overhead</dt><dd>{result.adaptiveRefinement.totalTimeMs.toFixed(2)} ms</dd></div>
          </dl>
          <div className="semantic-decisions">
            {result.adaptiveRefinement.earlyExitReason && <p>{result.adaptiveRefinement.earlyExitReason}</p>}
            {result.adaptiveRefinement.adapterUsage.map((usage) => <p key={usage.adapter}>{usage.adapter}: {usage.attempts} attempts / {usage.accepts} accepts · {usage.costMs.toFixed(2)} ms</p>)}
            {result.adaptiveRefinement.attempts.map((attempt, index) => <details key={`${attempt.round}-${attempt.regionId}-${index}`}><summary><span>Round {attempt.round} · Region #{attempt.regionId}</span><strong>{attempt.accepted ? "ACCEPT" : "REJECT"}</strong></summary><p>{attempt.cause} · {attempt.adapter}/{attempt.operation} · {attempt.shapeId}</p>{attempt.segmentIds.length > 0 && <p>Segments {attempt.segmentIds.join(", ")}</p>}{attempt.groupId && <p>Group {attempt.groupId}</p>}<p>{attempt.reason}</p><p>Local {attempt.localErrorBefore.toFixed(4)} → {attempt.localErrorAfter.toFixed(4)} · fidelity {attempt.fidelityBefore.toFixed(4)} → {attempt.fidelityAfter.toFixed(4)} · {attempt.candidates} candidates · {attempt.costMs.toFixed(2)} ms</p></details>)}
          </div>
        </section>
      )}
      {result?.simplification && (
        <section className="stats-section semantic-debug">
          <div className="section-title"><h3>Bézier simplification</h3><span className="status-pill">{result.simplification.pathsSimplified} CLEANED</span></div>
          <dl>
            <div><dt>Topology</dt><dd>{result.simplification.topologyAnalysisTimeMs.toFixed(2)} ms</dd></div>
            <div><dt>Curve fitting</dt><dd>{result.simplification.fittingTimeMs.toFixed(2)} ms</dd></div>
            <div><dt>Geometry gates</dt><dd>{result.simplification.geometricChecksTimeMs.toFixed(2)} ms</dd></div>
            <div><dt>Raster gates</dt><dd>{result.simplification.rasterValidationTimeMs.toFixed(2)} ms</dd></div>
            <div><dt>Nodes</dt><dd>{result.simplification.beforeNodes} → {result.simplification.afterNodes}</dd></div>
            <div><dt>Commands</dt><dd>{result.simplification.beforeCommands} → {result.simplification.afterCommands}</dd></div>
          </dl>
          <div className="semantic-decisions">
            {result.simplification.diagnostics.map((path) => <details key={path.shapeId}><summary><span>{path.shapeId}</span><strong>{path.status}</strong></summary><p>{path.reason}</p><p>Subpaths {path.before.subpaths} · anchors {path.before.anchors} → {path.after.anchors} · topology {path.topologyUnchanged ? "unchanged" : "unverified"}</p></details>)}
          </div>
        </section>
      )}
      {result?.appearance && (
        <section className="stats-section semantic-debug paint-debug">
          <div className="section-title"><h3>Paint & strokes</h3><span className="status-pill">{result.appearance.strokesReconstructed} STROKES</span></div>
          <dl>
            <div><dt>Alpha analysis</dt><dd>{result.appearance.alphaAnalysisTimeMs.toFixed(2)} ms</dd></div>
            <div><dt>Stroke geometry</dt><dd>{result.appearance.strokeGeometryAnalysisTimeMs.toFixed(2)} ms</dd></div>
            <div><dt>Raster gates</dt><dd>{result.appearance.rasterValidationTimeMs.toFixed(2)} ms</dd></div>
            <div><dt>Fills</dt><dd>{result.appearance.beforeFillCount} → {result.appearance.afterFillCount}</dd></div>
            <div><dt>Strokes</dt><dd>{result.appearance.beforeStrokeCount} → {result.appearance.afterStrokeCount}</dd></div>
            <div><dt>Opacity fills</dt><dd>{result.appearance.opacityFillsReconstructed}</dd></div>
          </dl>
          <div className="semantic-decisions">
            {result.appearance.diagnostics.map((shape) => <details key={shape.shapeId}><summary><span>{shape.shapeId}</span><strong>{shape.strokeKind ?? shape.alphaClass}</strong></summary><p>{shape.alphaDecision}</p><p>{shape.strokeDecision}</p>{shape.strokeWidthPx != null && <p>Width {shape.strokeWidthPx.toFixed(3)} px · variation {((shape.widthStatistics?.relativeVariation ?? 0) * 100).toFixed(2)}% · {shape.lineCap}/{shape.lineJoin}</p>}</details>)}
          </div>
        </section>
      )}
      {result?.compositing && (
        <section className="stats-section semantic-debug paint-debug composite-debug">
          <div className="section-title"><h3>Composite layers</h3><span className="status-pill">{result.compositing.groupsReconstructed} GROUPS</span></div>
          <dl>
            <div><dt>Overlap graph</dt><dd>{result.compositing.overlapGraphTimeMs.toFixed(2)} ms</dd></div>
            <div><dt>Evidence</dt><dd>{result.compositing.evidenceAnalysisTimeMs.toFixed(2)} ms</dd></div>
            <div><dt>Solving</dt><dd>{result.compositing.candidateSolvingTimeMs.toFixed(2)} ms</dd></div>
            <div><dt>Raster gates</dt><dd>{result.compositing.rasterValidationTimeMs.toFixed(2)} ms</dd></div>
          </dl>
          <div className="semantic-decisions">
            {result.compositing.skipReason && <p>{result.compositing.skipReason}</p>}
            {result.compositing.diagnostics.map((group) => <details key={group.groupId}><summary><span>Composite Group #{group.groupId}</span><strong>{group.accepted ? "ACCEPT" : "RETAIN"}</strong></summary><p>{group.reason}</p><p>Shapes {group.shapeIds.join(", ")} · overlap {group.overlapPixels} px · agreement {(group.overlapAgreement * 100).toFixed(1)}%</p>{group.layers.map((layer) => <p key={layer.shapeId}>{layer.shapeId}: {layer.color} at {(layer.opacity * 100).toFixed(1)}% · exclusive {(layer.exclusiveAreaRatio * 100).toFixed(1)}% · confidence {(layer.confidence * 100).toFixed(1)}%</p>)}<p>Overlap perceptual {group.overlapPerceptualBefore.toFixed(4)} → {group.overlapPerceptualAfter.toFixed(4)} · alpha {group.overlapAlphaBefore.toFixed(4)} → {group.overlapAlphaAfter.toFixed(4)}</p><p>Global fidelity {group.globalFidelityBefore.toFixed(4)} → {group.globalFidelityAfter.toFixed(4)}</p></details>)}
          </div>
        </section>
      )}
      {result?.pretrace && (
        <section className="stats-section semantic-debug paint-debug composite-debug">
          <div className="section-title"><h3>Pre-trace layers</h3><span className="status-pill">{result.pretrace.accepted ? "ACCEPT" : "RETAIN"}</span></div>
          <dl>
            {result.pretrace.background && <><div><dt>Background</dt><dd>{result.pretrace.background.color}</dd></div><div><dt>Background confidence</dt><dd>{(result.pretrace.background.confidence * 100).toFixed(1)}%</dd></div><div><dt>Perimeter agreement</dt><dd>{(result.pretrace.background.borderRatio * 100).toFixed(1)}%</dd></div><div><dt>Background MAD</dt><dd>{result.pretrace.background.variance.toFixed(4)}</dd></div></>}
            <div><dt>Background analysis</dt><dd>{result.pretrace.backgroundAnalysisTimeMs.toFixed(2)} ms</dd></div>
            <div><dt>Inversion</dt><dd>{result.pretrace.inversionTimeMs.toFixed(2)} ms</dd></div>
            <div><dt>Pseudo-alpha</dt><dd>{result.pretrace.pseudoAlphaTimeMs.toFixed(2)} ms</dd></div>
            <div><dt>Segmentation</dt><dd>{result.pretrace.segmentationTimeMs.toFixed(2)} ms</dd></div>
            <div><dt>Edge evidence</dt><dd>{result.pretrace.edgeAnalysisTimeMs.toFixed(2)} ms</dd></div>
            <div><dt>Geometry</dt><dd>{result.pretrace.geometryHypothesisTimeMs.toFixed(2)} ms</dd></div>
            <div><dt>Overlap IoU</dt><dd>{(result.pretrace.overlapIou * 100).toFixed(1)}%</dd></div>
            <div><dt>Fidelity</dt><dd>{result.pretrace.vtracerFidelity.toFixed(3)} → {result.pretrace.layerFidelity.toFixed(3)}</dd></div>
          </dl>
          <div className="semantic-decisions">
            <p>{result.pretrace.reason}</p>
            {result.pretrace.inversion.map((region) => <details key={region.layer}><summary><span>Inversion {region.layer}</span><strong>{region.condition}</strong></summary><p>{region.observedComposite} over {result.pretrace?.background?.color} → {region.foreground} at {(region.objectOpacity * 100).toFixed(1)}%</p><p>Residual {region.residual.toFixed(4)} · channel disagreement {region.channelAlphaDisagreement.toFixed(4)} · confidence {(region.confidence * 100).toFixed(1)}%</p></details>)}
            {result.pretrace.layers.map((layer) => <details key={layer.id}><summary><span>{layer.id}</span><strong>{layer.primitive}</strong></summary><p>{layer.estimatedColor} at {(layer.estimatedOpacity * 100).toFixed(1)}% · paint confidence {(layer.paintConfidence * 100).toFixed(1)}%</p><p>Observed boundary {(layer.observedBoundaryRatio * 100).toFixed(1)}% · extrapolated {(layer.extrapolatedBoundaryRatio * 100).toFixed(1)}% · RMS {layer.fitRmsPx.toFixed(3)} px</p></details>)}
          </div>
        </section>
      )}
        </div>
      )}
    </aside>
  );
}
