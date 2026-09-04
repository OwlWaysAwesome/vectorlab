# VectorLab — Post-V1 Roadmap

This document outlines architectural and functional directions planned for future releases following the completion and freeze of **VectorLab V1**.

In accordance with release principles, the V1 reconstruction pipeline is frozen to guarantee strict determinism, mathematical stability, zero sentinel contamination, and high performance. The items below represent candidate areas for future investigation and post-V1 milestones.

---

## 1. Advanced Paint & Color Semantics

- **Linear & Radial Gradients**:
  - Analytical gradient vector fitting across multi-stop color transitions.
  - Identification of gradient axes, focal points, and color stop distributions.
  - Clean `<linearGradient>` and `<radialGradient>` SVG serialization without stepped raster banding.
- **Mesh & Conical Gradients**:
  - High-order patch mesh fitting for complex continuous tone illustrations.
- **Variable-Width Artistic Strokes**:
  - Pressure profile modeling and spine-based skeletal reconstruction for calligraphic and tapered strokes.

---

## 2. Extended Geometry & Curve Reconstruction

- **Higher-Order Semantic Primitives**:
  - Direct recognition and fitting of stars, regular polygons, rounded trapezoids, capsules, and concentric rings.
- **Constraint-Based Global Solving**:
  - Global geometric constraint networks (co-linearity, parallelism, perpendicularity, concentricity, equal radii, and tangent continuity).
  - Non-linear least-squares joint optimization across multi-shape boundary clusters.
- **Advanced Low-Resolution Pixel Hallucination / Prior Models**:
  - Optional machine-learning or learned geometric proposal generator to suggest plausible edge boundaries for severely pixelated 16×16 icons without affecting core deterministic pipeline.

---

## 3. Inverse Graphics & Compositing

- **Blend Modes & Multi-Layer Compositing**:
  - Recognition of Multiply, Screen, Overlay, and Darken compositing interactions.
  - Decomposition of blurred drop shadows and glow effects into clean SVG `<filter>` definitions or vector approximations.
- **Nested Clip Paths & Alpha Masks**:
  - Analytical boundary intersection for deep clip path topologies.

---

## 4. Export & Workflow Integrations

- **Additional Vector Export Formats**:
  - **PDF**: Direct high-precision PDF document generation with embedded CMYK/RGB profiles.
  - **EPS**: Encapsulated PostScript export for legacy print production.
  - **DXF**: Clean CAD spline and polyline export for CNC, laser cutting, and plotting.
- **Design Tool Integrations**:
  - Native Figma plugin for direct vector paste into active canvas.
  - Adobe Illustrator / Affinity Designer extension.
- **Batch Processing & CLI Distribution**:
  - Standalone headless CLI binary (`vectorlab-cli`) for automated asset pipelines and CI/CD vectorization.

---

## 5. Performance & Hardware Acceleration

- **Metal / GPU Acceleration**:
  - Metal compute kernels for high-resolution distance transform computation and raster diff validation.
  - Multi-threaded SIMD parallelization for large image segmentation.
