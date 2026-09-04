// @vitest-environment jsdom
import "@testing-library/jest-dom/vitest";
import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { DEFAULT_OPTIONS, type VectorizationResult } from "../types/vectorization";
import { Inspector } from "./Inspector";

const result: VectorizationResult = {
  svg: "<svg/>", width: 128, height: 128, shapeCount: 2, nodeCount: 4, colorCount: 2, fillCount: 1, strokeCount: 1, hasOpacity: true,
  pathCommandCount: 0, primitiveTypes: { Circle: 1, Rect: 1 }, svgBytes: 180,
  vectorizationTimeMs: 25, tracingTimeMs: 18, sceneParsingTimeMs: 0, serializationTimeMs: 0,
  processingTimeMs: 48, hasTransparency: true, detectedPreset: "logo", warnings: [],
  semantic: {
    analysisTimeMs: 1, candidateValidationTimeMs: 12, cacheHits: 0, evaluatedShapes: 2, replacedShapes: 2,
    beforeNodeCount: 13, afterNodeCount: 4, beforePrimitiveTypes: { Path: 2 }, afterPrimitiveTypes: { Circle: 1, Rect: 1 },
    diagnostics: [{ shapeId: "shape-1", originalGeometry: "Path", chosenGeometry: "Circle", originalNodes: 8, finalNodes: 0, reconstructed: true, confidence: .98, fitErrorPx: .2, localFidelityDelta: -.01, globalFidelityDelta: -.01, bounds: { x: 10, y: 10, width: 40, height: 40 }, candidates: [], decision: "Accepted Circle" }],
  },
  simplification: null,
  appearance: {
    alphaAnalysisTimeMs: .2, strokeGeometryAnalysisTimeMs: .1, centerlineFittingTimeMs: 0, rasterValidationTimeMs: 3,
    cacheHits: 0, shapesEvaluated: 2, opacityFillsReconstructed: 1, strokesReconstructed: 1,
    beforeFillCount: 2, afterFillCount: 1, beforeStrokeCount: 0, afterStrokeCount: 1,
    beforeColorCount: 2, afterColorCount: 2, hasOpacity: true,
    background: { color: [0, 0, 0], alpha: 0, confidence: 1 }, diagnostics: [],
  },
  compositing: {
    overlapGraphTimeMs: .1, evidenceAnalysisTimeMs: .4, candidateSolvingTimeMs: .1, rasterValidationTimeMs: 2,
    cacheHits: 0, groupsEvaluated: 1, groupsReconstructed: 1, skipReason: null,
    diagnostics: [{ groupId: 1, shapeIds: ["shape-1", "shape-2"], overlapPixels: 220,
      layers: [{ shapeId: "shape-1", exclusiveAreaRatio: .4, exclusivePixels: 300, color: "#ef334f", opacity: .5, alphaMad: 0, colorMad: 0, confidence: .98 }],
      originalOrder: ["shape-1", "shape-2"], finalOrder: ["shape-1", "shape-2"], overlapAgreement: .99,
      overlapPerceptualBefore: .2, overlapPerceptualAfter: .01, overlapAlphaBefore: .1, overlapAlphaAfter: 0,
      localFidelityBefore: 88, localFidelityAfter: 99, globalFidelityBefore: 88, globalFidelityAfter: 99,
      accepted: true, reason: "Accepted" }],
  },
  structure: { discoveryTimeMs: .1, geometryMatchingTimeMs: .1, jointFittingTimeMs: .1, rasterValidationTimeMs: 1, candidatesEvaluated: 1, relationsAccepted: 1, mirrorGroups: 1, repeatedGroups: 0, sharedRadii: 0, sharedDimensions: 0, alignments: 0, equalSpacingGroups: 0, rotationalGroups: 0, relations: [{ kind: "verticalMirror", memberShapes: ["shape-1", "shape-2"], confidence: .98, geometricError: .1, rasterDelta: .01, complexityDelta: 0, accepted: true, axis: 64, canonicalValue: null, beforeValues: [], reason: "Accepted joint fit" }] },
  lowResolution: { rasterWidth: 32, rasterHeight: 32, apparentWidth: 32, apparentHeight: 32, apparentPixelScale: 1, degradationClass: "NativeLowResolution", confidence: .92, pixelArt: false, classificationTimeMs: .1, sourceGridTimeMs: .1, edgeExtractionTimeMs: .2, primitiveFittingTimeMs: .1, maskTracingTimeMs: 0, validationTimeMs: 2, eligible: true, accepted: true, baselineFidelity: 97, candidateFidelity: 98, reason: "Accepted", primitives: [{ shapeId: "lowres-1", kind: "Circle", observedEdgeSamples: 24, coverage: .9, fitRmsPx: .2, confidence: .96, uncertaintyPx: .1, accepted: true }], freeforms: [] },
  adaptiveRefinement: { initialFidelity: 98.7, finalFidelity: 99.1, rounds: 1, errorRegions: 2, regionsExamined: 1, operationsTried: 1, candidatesRendered: 4, rasterPixelsRendered: 65536, acceptedChanges: 1, cacheHits: 0, additionalLowresInvocations: 0, additionalBezierInvocations: 0, structuralGroupRenders: 0, compositingRetries: 0, errorAnalysisTimeMs: 1, clusteringTimeMs: .1, attributionTimeMs: .1, planningTimeMs: .1, candidateGenerationTimeMs: .1, localValidationTimeMs: 2, globalValidationTimeMs: 1, totalTimeMs: 5, fidelityGainPer100ms: 8, earlyExitReason: null, regions: [], adapterUsage: [{ adapter: "Primitive", attempts: 1, accepts: 1, costMs: 4, fidelityGain: .4 }], attempts: [{ round: 1, regionId: 1, shapeId: "shape-1", cause: "primitiveMismatch", operation: "RefinePrimitive", adapter: "Primitive", segmentIds: [], groupId: null, candidates: 4, localErrorBefore: .1, localErrorAfter: .05, fidelityBefore: 98.7, fidelityAfter: 99.1, accepted: true, reason: "Accepted", costMs: 4 }] },
  pretrace: {
    backgroundAnalysisTimeMs: 0, inversionTimeMs: 0, pseudoAlphaTimeMs: 0, background: null, inversion: [],
    eligibilityTimeMs: .1, segmentationTimeMs: .3, edgeAnalysisTimeMs: .4,
    geometryHypothesisTimeMs: .5, alternateTraceTimeMs: 0, validationTimeMs: 2,
    cacheHits: 0, eligible: true, accepted: true, observedOverlapPixels: 220,
    predictedOverlapPixels: 218, overlapIou: .98, paintAgreement: .995,
    stacking: "A over B", vtracerFidelity: 88, layerFidelity: 99.8,
    layerPerceptualError: .001, layerAlphaError: .001, layerEdgeError: .002,
    reason: "Accepted layer-aware scene", layers: [{ id: "pretrace-layer-a", primitive: "Circle",
      estimatedColor: "#ef334f", estimatedOpacity: .5, paintConfidence: .99,
      observedBoundaryRatio: .7, extrapolatedBoundaryRatio: .3, independentFragments: 1,
      fitRmsPx: .2, fitMaxErrorPx: .4, geometryConfidence: .95, geometrySupportPixels: 500 }],
  },
  validation: { width: 128, height: 128, meanAbsolutePixelError: 0, perceptualColorError: 0, alphaError: 0, edgeError: 0, rasterFidelity: 99.9, rasterizationTimeMs: 1, metricsTimeMs: 4, differenceTimeMs: 2, totalValidationTimeMs: 7, cacheHit: false, differenceMaps: null },
};

describe("Inspector semantic geometry", () => {
  it("shows a compact primitive summary", () => {
    const onOptionsChange = vi.fn();
    render(<Inspector options={DEFAULT_OPTIONS} result={result} validationPending={false} onOptionsChange={onOptionsChange} />);
    expect(screen.getByText("1 Circle · 1 Rect")).toBeInTheDocument();
    expect(screen.getAllByText("Strokes")[0].parentElement).toHaveTextContent("1");
    expect(screen.getByText("Opacity").parentElement).toHaveTextContent("Yes");
    expect(screen.getByText("Composite layers")).toBeInTheDocument();
    expect(screen.getByText("Composite Group #1")).toBeInTheDocument();
    expect(screen.getByText("Pre-trace layers")).toBeInTheDocument();
    expect(screen.getByLabelText("Background")).toHaveValue("auto");
    expect(screen.getByText("Structural intent")).toBeInTheDocument();
    expect(screen.getByText("Low-resolution analysis")).toBeInTheDocument();
    expect(screen.getByText("Adaptive refinement")).toBeInTheDocument();
    fireEvent.change(screen.getByLabelText("Background"), { target: { value: "white" } });
    expect(onOptionsChange).toHaveBeenCalledWith(expect.objectContaining({ background: { mode: "white", color: null } }));
  });
});
