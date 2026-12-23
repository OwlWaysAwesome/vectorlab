import type { PaletteSwatch, SvgEdits } from "../types/vectorization";

const SHAPE_TAGS = new Set(["path", "circle", "ellipse", "rect", "polygon", "polyline", "line"]);

export function normalizeHexColor(raw: string | null | undefined): string | null {
  if (!raw) return null;
  const trimmed = raw.trim().toLowerCase();
  if (trimmed === "none" || trimmed === "transparent" || trimmed.startsWith("url(")) {
    return null;
  }
  if (/^#[0-9a-f]{6}$/.test(trimmed)) return trimmed;
  if (/^#[0-9a-f]{3}$/.test(trimmed)) {
    return `#${trimmed[1]}${trimmed[1]}${trimmed[2]}${trimmed[2]}${trimmed[3]}${trimmed[3]}`;
  }
  const rgbMatch = /^rgb\(\s*(\d+)\s*,\s*(\d+)\s*,\s*(\d+)\s*\)$/.exec(trimmed);
  if (rgbMatch) {
    const toHex = (v: string) => Math.max(0, Math.min(255, Number(v))).toString(16).padStart(2, "0");
    return `#${toHex(rgbMatch[1])}${toHex(rgbMatch[2])}${toHex(rgbMatch[3])}`;
  }
  const named: Record<string, string> = {
    black: "#000000",
    white: "#ffffff",
    red: "#ff0000",
    green: "#008000",
    blue: "#0000ff",
  };
  return named[trimmed] ?? null;
}

function hexToRgb(hex: string): [number, number, number] {
  return [
    parseInt(hex.slice(1, 3), 16),
    parseInt(hex.slice(3, 5), 16),
    parseInt(hex.slice(5, 7), 16),
  ];
}

function colorDistSq(a: string, b: string): number {
  const [ar, ag, ab] = hexToRgb(a);
  const [br, bg, bb] = hexToRgb(b);
  const dr = ar - br;
  const dg = ag - bg;
  const db = ab - bb;
  return dr * dr + dg * dg + db * db;
}

export function extractPalette(svg: string): PaletteSwatch[] {
  const parser = new DOMParser();
  const doc = parser.parseFromString(svg, "image/svg+xml");
  const counts = new Map<string, number>();

  for (const el of Array.from(doc.querySelectorAll("*"))) {
    const tag = el.tagName.toLowerCase();
    if (SHAPE_TAGS.has(tag)) {
      const fill = normalizeHexColor(el.getAttribute("fill"));
      const stroke = normalizeHexColor(el.getAttribute("stroke"));
      if (fill) counts.set(fill, (counts.get(fill) ?? 0) + 1);
      if (stroke && stroke !== fill) counts.set(stroke, (counts.get(stroke) ?? 0) + 1);
    } else if (tag === "stop") {
      const stopColor = normalizeHexColor(el.getAttribute("stop-color"));
      if (stopColor) counts.set(stopColor, (counts.get(stopColor) ?? 0) + 1);
    }
  }

  return Array.from(counts.entries())
    .map(([color, count]) => ({ color, count }))
    .sort((a, b) => b.count - a.count || a.color.localeCompare(b.color));
}

export function buildQuantizedColorMap(swatches: PaletteSwatch[], maxColors: number): Record<string, string> {
  if (maxColors <= 0 || swatches.length <= maxColors) return {};
  const kept = swatches.slice(0, maxColors).map((s) => s.color);
  const map: Record<string, string> = {};
  for (const swatch of swatches.slice(maxColors)) {
    let best = kept[0];
    let bestDist = Infinity;
    for (const candidate of kept) {
      const dist = colorDistSq(swatch.color, candidate);
      if (dist < bestDist) {
        bestDist = dist;
        best = candidate;
      }
    }
    map[swatch.color] = best;
  }
  return map;
}

export function hasActiveSvgEdits(edits: SvgEdits): boolean {
  return (
    Object.keys(edits.colorMap).length > 0
    || edits.hiddenColors.length > 0
    || edits.hiddenShapeIds.length > 0
    || edits.maxColors !== null
  );
}

export function applySvgEdits(svg: string, edits: SvgEdits): string {
  if (!hasActiveSvgEdits(edits)) return svg;

  const parser = new DOMParser();
  const doc = parser.parseFromString(svg, "image/svg+xml");
  const root = doc.documentElement;
  if (!root || root.tagName.toLowerCase() !== "svg") return svg;

  const palette = extractPalette(svg);
  const quantized = edits.maxColors ? buildQuantizedColorMap(palette, edits.maxColors) : {};
  const resolveColor = (hex: string): string => {
    const step1 = quantized[hex] ?? hex;
    return edits.colorMap[step1] ?? edits.colorMap[hex] ?? step1;
  };
  const hiddenColorSet = new Set(edits.hiddenColors.map((c) => c.toLowerCase()));
  const hiddenShapeSet = new Set(edits.hiddenShapeIds);

  const toRemove: Element[] = [];
  for (const el of Array.from(root.querySelectorAll("*"))) {
    const tag = el.tagName.toLowerCase();
    if (SHAPE_TAGS.has(tag)) {
      const id = el.getAttribute("id") ?? "";
      if (id && hiddenShapeSet.has(id)) {
        toRemove.push(el);
        continue;
      }
      const rawFill = normalizeHexColor(el.getAttribute("fill"));
      const rawStroke = normalizeHexColor(el.getAttribute("stroke"));
      const mappedFill = rawFill ? resolveColor(rawFill) : null;
      const mappedStroke = rawStroke ? resolveColor(rawStroke) : null;

      const fillHidden = rawFill != null && (hiddenColorSet.has(rawFill) || (mappedFill != null && hiddenColorSet.has(mappedFill)));
      const strokeHidden = rawStroke != null && (hiddenColorSet.has(rawStroke) || (mappedStroke != null && hiddenColorSet.has(mappedStroke)));

      if ((rawFill && fillHidden && (!rawStroke || strokeHidden)) || (!rawFill && rawStroke && strokeHidden)) {
        toRemove.push(el);
        continue;
      }
      if (rawFill && mappedFill && mappedFill !== rawFill) {
        el.setAttribute("fill", mappedFill);
      }
      if (rawStroke && mappedStroke && mappedStroke !== rawStroke) {
        el.setAttribute("stroke", mappedStroke);
      }
    } else if (tag === "stop") {
      const rawStop = normalizeHexColor(el.getAttribute("stop-color"));
      if (rawStop) {
        const mapped = resolveColor(rawStop);
        if (mapped !== rawStop) el.setAttribute("stop-color", mapped);
      }
    }
  }

  // Keep at least one vector shape so the SVG never becomes invalid/empty
  const allShapes = Array.from(root.querySelectorAll("*")).filter((el) => SHAPE_TAGS.has(el.tagName.toLowerCase()));
  if (toRemove.length < allShapes.length) {
    for (const el of toRemove) {
      el.remove();
    }
  }

  return new XMLSerializer().serializeToString(root);
}

export function normalizeSvgForFigma(svg: string): string {
  const parser = new DOMParser();
  const doc = parser.parseFromString(svg, "image/svg+xml");
  const root = doc.documentElement;
  if (!root || root.tagName.toLowerCase() !== "svg") return svg;

  if (!root.getAttribute("xmlns")) {
    root.setAttribute("xmlns", "http://www.w3.org/2000/svg");
  }
  const viewBox = root.getAttribute("viewBox");
  if (viewBox) {
    const parts = viewBox.trim().split(/[\s,]+/).map(Number);
    if (parts.length === 4 && parts.every((n) => Number.isFinite(n))) {
      if (!root.getAttribute("width")) root.setAttribute("width", String(parts[2]));
      if (!root.getAttribute("height")) root.setAttribute("height", String(parts[3]));
    }
  }
  // Remove empty <g> containers that add noise on Figma paste
  for (const g of Array.from(root.querySelectorAll("g"))) {
    if (g.children.length === 0) g.remove();
  }
  return new XMLSerializer().serializeToString(root);
}
