// @vitest-environment jsdom
import "@testing-library/jest-dom/vitest";
import { fireEvent, render, screen } from "@testing-library/react";
import { beforeAll, describe, expect, it, vi } from "vitest";
import type { SourceImage, VectorizationResult } from "../types/vectorization";
import { Workspace } from "./Workspace";

const source: SourceImage = {
  file: new File([new Uint8Array([1])], "fixture.png", { type: "image/png" }),
  url: "blob:source",
  bytes: [1],
  width: 128,
  height: 128,
};

const result: VectorizationResult = {
  svg: '<svg xmlns="http://www.w3.org/2000/svg"><path d="M0 0L1 1"/></svg>',
  width: 128, height: 128, shapeCount: 1, nodeCount: 2, colorCount: 1, fillCount: 1, strokeCount: 0, hasOpacity: false,
  pathCommandCount: 2, primitiveTypes: { Path: 1 }, svgBytes: 72,
  vectorizationTimeMs: 3, tracingTimeMs: 2, sceneParsingTimeMs: 0, serializationTimeMs: 0, processingTimeMs: 9, hasTransparency: true,
  detectedPreset: "logo", warnings: [],
  semantic: {
    analysisTimeMs: 1, candidateValidationTimeMs: 2, cacheHits: 0, evaluatedShapes: 1, replacedShapes: 1,
    beforeNodeCount: 8, afterNodeCount: 0, beforePrimitiveTypes: { Path: 1 }, afterPrimitiveTypes: { Circle: 1 },
    diagnostics: [{
      shapeId: "shape-1", originalGeometry: "Path", chosenGeometry: "Circle", originalNodes: 8, finalNodes: 0,
      reconstructed: true, confidence: 0.991, fitErrorPx: 0.31, localFidelityDelta: -0.02, globalFidelityDelta: -0.01,
      bounds: { x: 16, y: 16, width: 96, height: 96 }, candidates: [], decision: "Accepted Circle",
    }],
  },
  simplification: {
    topologyAnalysisTimeMs: .1, fittingTimeMs: .2, geometricChecksTimeMs: .1, rasterValidationTimeMs: 4,
    cacheHits: 0, pathsEvaluated: 1, pathsSimplified: 1, beforeNodes: 12, afterNodes: 5, beforeCommands: 14, afterCommands: 7,
    diagnostics: [{ shapeId: "shape-path", status: "accepted", reason: "Accepted", before: { subpaths: 1, anchors: 12, lines: 0, cubics: 11, quadratics: 0, arcs: 0, commands: 14 }, after: { subpaths: 1, anchors: 5, lines: 0, cubics: 4, quadratics: 0, arcs: 0, commands: 7 }, nodeReduction: .58, commandReduction: .5, topologyUnchanged: true, localFidelityDelta: -.01, globalFidelityDelta: -.001, bounds: { x: 10, y: 10, width: 90, height: 90 }, subpaths: [], originalPathData: "M10 10C20 20 30 20 40 10", simplifiedPathData: "M10 10C20 20 30 20 40 10", transform: [1,0,0,1,0,0], anchors: [{x:10,y:10},{x:40,y:10}], controlHandles: [{anchor:{x:10,y:10},control:{x:20,y:20}}] }],
  },
  appearance: null,
  compositing: null,
  pretrace: null,
  validation: {
    width: 128, height: 128, meanAbsolutePixelError: 0.01, perceptualColorError: 0.02,
    alphaError: 0.003, edgeError: 0.04, rasterFidelity: 98.765,
    rasterizationTimeMs: 2, metricsTimeMs: 3, differenceTimeMs: 1, totalValidationTimeMs: 6,
    cacheHit: false,
    differenceMaps: { absolutePngBase64: "AAAA", amplifiedPngBase64: "BBBB", edgePngBase64: "CCCC" },
  },
};

beforeAll(() => {
  Object.defineProperty(URL, "createObjectURL", { configurable: true, value: vi.fn(() => "blob:vector") });
  Object.defineProperty(URL, "revokeObjectURL", { configurable: true, value: vi.fn() });
});

describe("Workspace difference mode", () => {
  it("shows cached difference maps and switches visualization without recomputation", () => {
    render(<Workspace source={source} result={result} isProcessing={false} progressLabel="Working" inspectorMode="difference" validationPending={false} error={null} onOpen={vi.fn()} onFile={vi.fn()} />);
    expect(screen.getByAltText("Absolute difference map")).toHaveAttribute("src", "data:image/png;base64,AAAA");
    expect(screen.getByText("98.77%")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "amplified" }));
    expect(screen.getByAltText("Amplified difference map")).toHaveAttribute("src", "data:image/png;base64,BBBB");
  });

  it("shows pending validation while work is running", () => {
    render(<Workspace source={source} result={null} isProcessing progressLabel="Working" inspectorMode="difference" validationPending error={null} onOpen={vi.fn()} onFile={vi.fn()} />);
    expect(screen.getByText("Calculating…")).toBeInTheDocument();
  });

  it("labels reconstructed primitives in Geometry mode", () => {
    render(<Workspace source={source} result={result} isProcessing={false} progressLabel="Working" inspectorMode="geometry" validationPending={false} error={null} onOpen={vi.fn()} onFile={vi.fn()} />);
    expect(screen.getByLabelText("Semantic geometry overlay")).toBeInTheDocument();
    expect(screen.getByText("Circle")).toHaveClass("reconstructed");
    expect(screen.getByText("Circle")).toHaveAttribute("title", expect.stringContaining("Path → Circle"));
  });

  it("shows the developer before/after path overlay in Nodes mode", () => {
    render(<Workspace source={source} result={result} isProcessing={false} progressLabel="Working" inspectorMode="nodes" validationPending={false} error={null} onOpen={vi.fn()} onFile={vi.fn()} />);
    expect(screen.getByLabelText("Original and simplified path overlay")).toBeInTheDocument();
  });

  it("renders wireframe and region overlays in Paths and Regions modes", () => {
    const { rerender } = render(<Workspace source={source} result={result} isProcessing={false} progressLabel="Working" inspectorMode="paths" validationPending={false} error={null} onOpen={vi.fn()} onFile={vi.fn()} />);
    expect(screen.getByAltText("Vector wireframe paths")).toBeInTheDocument();
    rerender(<Workspace source={source} result={result} isProcessing={false} progressLabel="Working" inspectorMode="regions" validationPending={false} error={null} onOpen={vi.fn()} onFile={vi.fn()} />);
    expect(screen.getByAltText("Vector region boundaries")).toBeInTheDocument();
    expect(screen.getByLabelText("Segmented region bounds overlay")).toBeInTheDocument();
  });

  it("shows the batch queue strip and export-all button when multiple files are loaded", () => {
    const onExportAll = vi.fn();
    const secondSource: SourceImage = { ...source, file: new File([new Uint8Array([2])], "second.png", { type: "image/png" }), url: "blob:second" };
    render(
      <Workspace
        source={source}
        result={result}
        isProcessing={false}
        progressLabel="Working"
        inspectorMode="artwork"
        validationPending={false}
        error={null}
        onOpen={vi.fn()}
        onFile={vi.fn()}
        batchItems={[
          { id: "1", source, result, status: "done", error: null },
          { id: "2", source: secondSource, result: null, status: "queued", error: null },
        ]}
        activeBatchId="1"
        onExportAll={onExportAll}
      />,
    );
    expect(screen.getByLabelText("Batch queue")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: /Export All \(1\/2\)/i }));
    expect(onExportAll).toHaveBeenCalledTimes(1);
  });
});
