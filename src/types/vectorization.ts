export type ProcessingMode = "fast" | "balanced" | "maxPrecision";
export type Preset = "auto" | "logo" | "illustration" | "lineArt" | "detailed";
export type InspectorMode = "artwork" | "paths" | "nodes" | "regions" | "geometry" | "difference";
export type SymmetryMode = "off" | "conservative" | "strong";
export type DifferenceMode = "absolute" | "amplified" | "edge";
export type ExportFormat = "svg" | "pdf" | "eps" | "dxf";

export interface PaletteSwatch {
  color: string;
  count: number;
}

export interface SvgEdits {
  colorMap: Record<string, string>;
  hiddenColors: string[];
  hiddenShapeIds: string[];
  maxColors: number | null;
}

export const EMPTY_SVG_EDITS: SvgEdits = {
  colorMap: {},
  hiddenColors: [],
  hiddenShapeIds: [],
  maxColors: null,
};

export interface VectorizationOptions {
  mode: ProcessingMode;
  preset: Preset;
  colorPrecision: number;
  filterSpeckle: number;
  pathPrecision: number;
  cornerThreshold: number;
  lengthThreshold: number;
  spliceThreshold: number;
  hierarchical: boolean;
  background: { mode: "auto" | "transparent" | "white" | "black" | "custom"; color: string | null };
  structure: { symmetry: SymmetryMode; sharedGeometry: boolean; alignment: boolean };
}

export interface VectorizationRequest {
  filename: string;
  bytes?: number[];
  bytesBase64?: string;
  options: VectorizationOptions;
}

export interface VectorizationResult {
  svg: string;
  width: number;
  height: number;
  shapeCount: number;
  nodeCount: number;
  colorCount: number;
  fillCount: number;
  strokeCount: number;
  hasOpacity: boolean;
  pathCommandCount: number;
  primitiveTypes: Record<string, number>;
  svgBytes: number;
  vectorizationTimeMs: number;
  tracingTimeMs: number;
  sceneParsingTimeMs: number;
  serializationTimeMs: number;
  processingTimeMs: number;
  hasTransparency: boolean;
  detectedPreset: Exclude<Preset, "auto">;
  warnings: string[];
  semantic: SemanticPassSummary | null;
  simplification: SimplificationSummary | null;
  appearance: AppearanceSummary | null;
  compositing: CompositingSummary | null;
  pretrace: PretraceSummary | null;
  structure?: StructureSummary | null;
  lowResolution?: LowResSummary | null;
  adaptiveRefinement?: AdaptiveSummary | null;
  transparencySafety?: TransparencySafetyDiagnostics | null;
  validation: ValidationResult;
}

export interface TransparencySafetyDiagnostics {
  sourceTransparency: boolean;
  stableTransparentRatio: number;
  sentinelDerivedRegions: number;
  rejectedBackgroundRegions: number;
  transparentLeakRatio: number;
  visiblePaintAgreement: number;
  decision: string;
  reason?: string | null;
}

export interface AdaptiveErrorRegion {
  id: number; x: number; y: number; width: number; height: number; pixelCount: number;
  totalError: number; averageError: number; peakError: number; perceptualError: number;
  alphaError: number; edgeError: number; importance: number; contribution: number;
  involvedShapes: string[]; cause: string; shapeAttributions: ShapeErrorAttribution[];
  groupId: string | null; attributionConfidence: number;
}
export interface ShapeErrorAttribution {
  shapeId: string; coveredError: number; edgeError: number; interiorError: number;
  overlapError: number; zOrder: number; contributionConfidence: number;
}
export interface AdaptiveAttempt {
  round: number; regionId: number; shapeId: string; cause: string; operation: string;
  adapter: string; segmentIds: number[]; groupId: string | null;
  candidates: number; localErrorBefore: number; localErrorAfter: number;
  fidelityBefore: number; fidelityAfter: number; accepted: boolean; reason: string; costMs: number;
}
export interface AdapterUsage { adapter: string; attempts: number; accepts: number; costMs: number; fidelityGain: number; }
export interface AdaptiveSummary {
  initialFidelity: number; finalFidelity: number; rounds: number; errorRegions: number;
  regionsExamined: number; operationsTried: number; candidatesRendered: number;
  rasterPixelsRendered: number; acceptedChanges: number; cacheHits: number;
  additionalLowresInvocations: number; additionalBezierInvocations: number;
  structuralGroupRenders: number; compositingRetries: number;
  errorAnalysisTimeMs: number; clusteringTimeMs: number; attributionTimeMs: number;
  planningTimeMs: number; candidateGenerationTimeMs: number; localValidationTimeMs: number;
  globalValidationTimeMs: number; totalTimeMs: number; fidelityGainPer100ms: number;
  earlyExitReason: string | null; regions: AdaptiveErrorRegion[]; attempts: AdaptiveAttempt[];
  adapterUsage: AdapterUsage[];
}

export interface WidthStatistics {
  mean: number; median: number; standardDeviation: number; minimum: number; maximum: number; relativeVariation: number;
}
export interface CorrespondenceSample { outer: { x: number; y: number }; inner: { x: number; y: number }; center: { x: number; y: number }; width: number; }
export interface PaintDiagnostic {
  shapeId: string; originalGeometry: string; finalGeometry: string; alphaClass: string;
  interiorAlpha: number; interiorAlphaMad: number; boundaryAlpha: number; alphaConfidence: number;
  interiorSamples: number; boundarySamples: number; inferredColor: string; inferredOpacity: number | null;
  matteColor: string | null; matteConfidence: number; strokeKind: string | null; strokeWidthPx: number | null;
  widthStatistics: WidthStatistics | null; strokeConfidence: number | null; strokeFitErrorPx: number | null;
  lineCap: string | null; lineJoin: string | null; complexityReduction: number | null;
  localFidelityDelta: number | null; globalFidelityDelta: number | null;
  alphaDecision: string; strokeDecision: string; correspondences: CorrespondenceSample[];
}
export interface AppearanceSummary {
  alphaAnalysisTimeMs: number; strokeGeometryAnalysisTimeMs: number; centerlineFittingTimeMs: number; rasterValidationTimeMs: number;
  cacheHits: number; shapesEvaluated: number; opacityFillsReconstructed: number; strokesReconstructed: number;
  beforeFillCount: number; afterFillCount: number; beforeStrokeCount: number; afterStrokeCount: number;
  beforeColorCount: number; afterColorCount: number; hasOpacity: boolean;
  background: { color: [number, number, number]; alpha: number; confidence: number };
  diagnostics: PaintDiagnostic[];
}

export interface CompositeLayerEvidence {
  shapeId: string; exclusiveAreaRatio: number; exclusivePixels: number; color: string;
  opacity: number; alphaMad: number; colorMad: number; confidence: number;
}
export interface CompositeDiagnostic {
  groupId: number; shapeIds: string[]; overlapPixels: number; layers: CompositeLayerEvidence[];
  originalOrder: string[]; finalOrder: string[]; overlapAgreement: number;
  overlapPerceptualBefore: number; overlapPerceptualAfter: number;
  overlapAlphaBefore: number; overlapAlphaAfter: number;
  localFidelityBefore: number; localFidelityAfter: number;
  globalFidelityBefore: number; globalFidelityAfter: number;
  accepted: boolean; reason: string;
}
export interface CompositingSummary {
  overlapGraphTimeMs: number; evidenceAnalysisTimeMs: number; candidateSolvingTimeMs: number;
  rasterValidationTimeMs: number; cacheHits: number; groupsEvaluated: number;
  groupsReconstructed: number; skipReason: string | null; diagnostics: CompositeDiagnostic[];
}

export interface PretraceLayerDiagnostic {
  id: string; primitive: string; estimatedColor: string; estimatedOpacity: number;
  paintConfidence: number; observedBoundaryRatio: number; extrapolatedBoundaryRatio: number;
  independentFragments: number; fitRmsPx: number; fitMaxErrorPx: number;
  geometryConfidence: number; geometrySupportPixels: number;
}
export interface PretraceSummary {
  backgroundAnalysisTimeMs: number; inversionTimeMs: number; pseudoAlphaTimeMs: number;
  background: BackgroundEstimate | null; inversion: InversionDiagnostic[];
  eligibilityTimeMs: number; segmentationTimeMs: number; edgeAnalysisTimeMs: number;
  geometryHypothesisTimeMs: number; alternateTraceTimeMs: number; validationTimeMs: number;
  cacheHits: number; eligible: boolean; accepted: boolean; layers: PretraceLayerDiagnostic[];
  observedOverlapPixels: number; predictedOverlapPixels: number; overlapIou: number;
  paintAgreement: number; stacking: string; vtracerFidelity: number; layerFidelity: number;
  layerPerceptualError: number; layerAlphaError: number; layerEdgeError: number; reason: string;
}
export interface StructuralRelation {
  kind: string; memberShapes: string[]; confidence: number; geometricError: number;
  rasterDelta: number; complexityDelta: number; accepted: boolean; axis: number | null;
  canonicalValue: number | null; beforeValues: number[]; reason: string;
}
export interface StructureSummary {
  discoveryTimeMs: number; geometryMatchingTimeMs: number; jointFittingTimeMs: number;
  rasterValidationTimeMs: number; candidatesEvaluated: number; relationsAccepted: number;
  mirrorGroups: number; repeatedGroups: number; sharedRadii: number; sharedDimensions: number;
  alignments: number; equalSpacingGroups: number; rotationalGroups: number;
  relations: StructuralRelation[];
}
export interface LowResPrimitiveDiagnostic {
  shapeId: string; kind: string; observedEdgeSamples: number; coverage: number;
  fitRmsPx: number; confidence: number; uncertaintyPx: number; accepted: boolean;
}
export interface LowResFreeformDiagnostic {
  shapeId: string; sourcePixels: number; analyticalScale: number; components: number; holes: number;
  featureStability: number; cornersProtected: number; cuspsProtected: number;
  boundaryRmsPx: number; maximumDeviationPx: number; originalNodes: number; stabilizedNodes: number;
  coverageTimeMs: number; distanceFieldTimeMs: number; contourTimeMs: number;
  contourStabilizationTimeMs: number; maskRasterizationTimeMs: number;
  geometryTraceTimeMs: number; simplificationTimeMs: number;
  persistenceTimeMs: number;
  simplificationReason: string;
  topologyUnchanged: boolean; accepted: boolean; reason: string;
}
export interface LowResSummary {
  rasterWidth: number; rasterHeight: number; apparentWidth: number; apparentHeight: number;
  apparentPixelScale: number; degradationClass: string; confidence: number; pixelArt: boolean;
  classificationTimeMs: number; sourceGridTimeMs: number; edgeExtractionTimeMs: number;
  primitiveFittingTimeMs: number; maskTracingTimeMs: number; validationTimeMs: number;
  eligible: boolean; accepted: boolean; baselineFidelity: number; candidateFidelity: number;
  reason: string; primitives: LowResPrimitiveDiagnostic[]; freeforms: LowResFreeformDiagnostic[];
}
export interface BackgroundEstimate {
  color: string; rgb: [number, number, number]; confidence: number; coverageRatio: number;
  borderRatio: number; connectedRatio: number; cornerAgreement: number; variance: number;
  source: string; decision: string;
}
export interface InversionDiagnostic {
  layer: string; observedComposite: string; foreground: string; objectOpacity: number;
  residual: number; channelAlphaDisagreement: number; condition: string; confidence: number;
}

export interface PathComplexity {
  subpaths: number;
  anchors: number;
  lines: number;
  cubics: number;
  quadratics: number;
  arcs: number;
  commands: number;
}

export interface SubpathDecision {
  index: number;
  role: string;
  status: string;
  beforeAnchors: number;
  afterAnchors: number;
  fitRmsPx: number | null;
  maxErrorPx: number | null;
  protectedCorners: number;
  reason: string;
}

export interface ControlHandle { anchor: { x: number; y: number }; control: { x: number; y: number }; }

export interface PathSimplificationDiagnostic {
  shapeId: string;
  status: string;
  reason: string;
  before: PathComplexity;
  after: PathComplexity;
  nodeReduction: number;
  commandReduction: number;
  topologyUnchanged: boolean;
  localFidelityDelta: number | null;
  globalFidelityDelta: number | null;
  bounds: GeometryBounds | null;
  subpaths: SubpathDecision[];
  originalPathData: string;
  simplifiedPathData: string | null;
  transform: [number, number, number, number, number, number];
  anchors: Array<{ x: number; y: number }>;
  controlHandles: ControlHandle[];
}

export interface SimplificationSummary {
  topologyAnalysisTimeMs: number;
  fittingTimeMs: number;
  geometricChecksTimeMs: number;
  rasterValidationTimeMs: number;
  cacheHits: number;
  pathsEvaluated: number;
  pathsSimplified: number;
  beforeNodes: number;
  afterNodes: number;
  beforeCommands: number;
  afterCommands: number;
  diagnostics: PathSimplificationDiagnostic[];
}

export interface GeometryBounds { x: number; y: number; width: number; height: number; }

export interface CandidateDiagnostic {
  kind: string;
  fitRmsPx: number;
  maxErrorPx: number;
  confidence: number;
  localFidelity: number | null;
  globalFidelity: number | null;
  complexityNodes: number;
  complexityReduction: number;
  qualityScore: number | null;
  accepted: boolean;
  reason: string;
}

export interface ShapeSemanticDiagnostic {
  shapeId: string;
  originalGeometry: string;
  chosenGeometry: string;
  originalNodes: number;
  finalNodes: number;
  reconstructed: boolean;
  confidence: number | null;
  fitErrorPx: number | null;
  localFidelityDelta: number | null;
  globalFidelityDelta: number | null;
  bounds: GeometryBounds | null;
  candidates: CandidateDiagnostic[];
  decision: string;
}

export interface SemanticPassSummary {
  analysisTimeMs: number;
  candidateValidationTimeMs: number;
  cacheHits: number;
  evaluatedShapes: number;
  replacedShapes: number;
  beforeNodeCount: number;
  afterNodeCount: number;
  beforePrimitiveTypes: Record<string, number>;
  afterPrimitiveTypes: Record<string, number>;
  diagnostics: ShapeSemanticDiagnostic[];
}

export interface DifferenceMaps {
  absolutePngBase64: string;
  amplifiedPngBase64: string;
  edgePngBase64: string;
}

export interface ValidationResult {
  width: number;
  height: number;
  meanAbsolutePixelError: number;
  perceptualColorError: number;
  alphaError: number;
  edgeError: number;
  rasterFidelity: number;
  rasterizationTimeMs: number;
  metricsTimeMs: number;
  differenceTimeMs: number;
  totalValidationTimeMs: number;
  cacheHit: boolean;
  differenceMaps: DifferenceMaps | null;
}

export interface SourceImage {
  file: File;
  url: string;
  bytes?: number[];
  bytesBase64?: string;
  width: number;
  height: number;
}

export interface BatchItem {
  id: string;
  source: SourceImage;
  result: VectorizationResult | null;
  status: "queued" | "processing" | "done" | "error";
  error: string | null;
}

export const DEFAULT_OPTIONS: VectorizationOptions = {
  mode: "balanced",
  preset: "auto",
  colorPrecision: 7,
  filterSpeckle: 4,
  pathPrecision: 2,
  cornerThreshold: 60,
  lengthThreshold: 4,
  spliceThreshold: 45,
  hierarchical: true,
  background: { mode: "auto", color: null },
  structure: { symmetry: "conservative", sharedGeometry: true, alignment: true },
};
