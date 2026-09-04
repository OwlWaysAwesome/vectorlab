# VectorLab Benchmark Methodology & Evaluation

This document outlines the evaluation methodology, dataset structure, fidelity metrics, and internal results for VectorLab 1.0.0.

---

## 1. Benchmark Corpus Overview

The internal evaluation suite comprises **170 test cases** spanning four primary evaluation categories:

| Category | Cases | Description |
| :--- | :--- | :--- |
| **Primitives & Basic Geometry (A)** | 40 | Synthetic geometric primitives, circles, rounded rectangles, multi-shape icons, thin cutouts, and compound rings across multiple resolutions and formats (clean transparent PNG, quality-45 JPEG, nearest-neighbor downscaled). |
| **Strokes & Line Art (B)** | 40 | Outlined symbols, constant-width lines, round caps, corner joins, and variable stroke weights across clean, anti-aliased, and compressed raster inputs. |
| **Icons & Brand Glyphs (C)** | 50 | Production icons and glyphs from open icon collections (including Open Iconic, Twemoji, and OpenMoji) at resolutions ranging from 16×16 to 618×618. |
| **Complex & Low-Resolution (D)** | 40 | Low-resolution pixelated assets (16×16, 24×24, 32×32), semi-transparent alpha gradients, multi-layer overlaps, and structural symmetry challenges. |

---

## 2. Evaluation Modes

Each case is evaluated across all three user-selectable processing modes:
1. **Fast**: Low-latency conversion prioritizing quick geometric boundaries.
2. **Balanced** *(Recommended)*: Core pipeline with full primitive fitting, curve simplification, stroke inference, and topology preservation.
3. **Max Precision**: Extended parameter search, additional candidate evaluations, and adaptive error refinement.

Across the 170 cases, a total of **510 SVG outputs** are evaluated.

---

## 3. Evaluation Metrics

### Raster Fidelity (0%–100%)
To objectively measure visual reconstruction fidelity, the candidate SVG is rendered in memory at the source image resolution using `resvg` and compared pixel-by-pixel against the input raster:
- Color difference is computed per pixel using Delta-E (CIE L*a*b* color space).
- Alpha channel error is measured separately to catch fringe artifacts or matte bleed.
- The overall Raster Fidelity score reflects the percentage of visual information accurately reproduced.

### Topology Preservation
The generated vector scene is inspected for topological validity:
- Containment relationships must match the input (e.g., holes remain cutouts, nested rings remain separate).
- No self-intersecting or corrupted path segments are permitted.
- Background removal must not create pinholes or drop disconnected foreground components.

### XML & Vector Cleanliness
- **Strict XML Validity**: Every generated file must parse without errors under conforming XML/SVG parsers.
- **No Embedded Rasters**: Output must consist exclusively of scalable vector geometry (`<path>`, `<circle>`, `<rect>`, `<polygon>`, `<g>`). Zero `<image>` tags or data URLs are allowed.

---

## 4. Key V1 Evaluation Results

| Metric | Result |
| :--- | :--- |
| Total Evaluated Cases | 170 |
| Total SVG Outputs Evaluated | 510 |
| XML Validity Rate | 100% (510 / 510 valid) |
| Embedded Raster Contamination | 0 cases |
| Sentinel Color Contamination | 0 cases |
| Known Topology Regressions | 0 cases |
| Max Precision Regressions vs Balanced | 0 losses (21 wins, 149 ties) |
| Mean Target-Scope Fidelity | 98.32% |

---

## 5. Limitations of Automated Fidelity

While automated rasterization and Delta-E comparison provide a reliable regression safety net, automated metrics have documented limitations:
- **Perceptual Smoothing**: Subpixel smoothing and corner rounding may slightly reduce mathematical pixel fidelity while significantly improving visual aesthetics and geometric simplicity.
- **Node Count Tradeoffs**: An unsimplified polygon with thousands of points may achieve high raw pixel fidelity while being unusable in professional design tools. VectorLab balances fidelity against geometric simplicity and clean curve representation.
- **Color Quantization**: Heavy compression artifacts (such as JPEG ringing) are intentionally filtered rather than faithfully vectorized as geometry.
