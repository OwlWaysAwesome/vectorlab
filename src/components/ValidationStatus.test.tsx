// @vitest-environment jsdom
import "@testing-library/jest-dom/vitest";
import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import type { ValidationResult } from "../types/vectorization";
import { ValidationStatus } from "./ValidationStatus";

const validation: ValidationResult = {
  width: 128, height: 128, meanAbsolutePixelError: 0.01, perceptualColorError: 0.02,
  alphaError: 0.003, edgeError: 0.04, rasterFidelity: 98.765,
  rasterizationTimeMs: 2, metricsTimeMs: 3, differenceTimeMs: 4, totalValidationTimeMs: 9,
  cacheHit: false, differenceMaps: null,
};

describe("ValidationStatus", () => {
  it("displays pending validation state", () => {
    render(<ValidationStatus pending validation={null} />);
    expect(screen.getByText("Calculating…")).toBeInTheDocument();
  });

  it("displays and updates Raster Fidelity", () => {
    const view = render(<ValidationStatus pending={false} validation={validation} />);
    expect(screen.getByText("98.77%")).toBeInTheDocument();
    view.rerender(<ValidationStatus pending={false} validation={{ ...validation, rasterFidelity: 99.125 }} />);
    expect(screen.getByText("99.13%")).toBeInTheDocument();
  });
});
