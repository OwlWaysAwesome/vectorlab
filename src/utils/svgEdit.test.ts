// @vitest-environment jsdom
import { describe, expect, it } from "vitest";
import { EMPTY_SVG_EDITS } from "../types/vectorization";
import { applySvgEdits, extractPalette, normalizeSvgForFigma } from "./svgEdit";

const SAMPLE_SVG = `<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100" viewBox="0 0 100 100">
  <rect id="shape-1" x="0" y="0" width="100" height="100" fill="#ffffff"/>
  <circle id="shape-2" cx="40" cy="40" r="20" fill="#1e64dc"/>
  <circle id="shape-3" cx="70" cy="70" r="15" fill="#1f65dd"/>
  <path id="shape-4" d="M10 10L20 20" fill="none" stroke="#ef4444" stroke-width="2"/>
</svg>`;

describe("svgEdit palette and cleanup", () => {
  it("extracts distinct hex colors sorted by usage count", () => {
    const palette = extractPalette(SAMPLE_SVG);
    expect(palette.map((s) => s.color)).toEqual(["#1e64dc", "#1f65dd", "#ef4444", "#ffffff"]);
  });

  it("applies recolor, color hide, shape hide, and maxColors quantization", () => {
    const edited = applySvgEdits(SAMPLE_SVG, {
      ...EMPTY_SVG_EDITS,
      colorMap: { "#1e64dc": "#00aa55" },
      hiddenColors: ["#ffffff"],
      hiddenShapeIds: ["shape-4"],
    });
    expect(edited).toContain("#00aa55");
    expect(edited).not.toContain('id="shape-1"');
    expect(edited).not.toContain('id="shape-4"');

    const capped = applySvgEdits(SAMPLE_SVG, {
      ...EMPTY_SVG_EDITS,
      maxColors: 2,
    });
    expect(extractPalette(capped).length).toBeLessThanOrEqual(2);
  });

  it("normalizes SVG attributes cleanly for Figma paste", () => {
    const raw = '<svg viewBox="0 0 64 64"><g></g><rect x="0" y="0" width="64" height="64" fill="#111111"/></svg>';
    const normalized = normalizeSvgForFigma(raw);
    expect(normalized).toContain('xmlns="http://www.w3.org/2000/svg"');
    expect(normalized).toContain('width="64"');
    expect(normalized).toContain('height="64"');
    expect(normalized).not.toContain("<g");
  });
});
