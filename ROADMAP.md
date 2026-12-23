# VectorLab — Roadmap

This document tracks shipped post-V1 capabilities alongside future architectural and research directions.

---

## Shipped (Post-V1)

- [x] **Interactive Inspection & Workspace Polish**: Production **Paths**, **Nodes**, **Regions**, and **Geometry** overlays, **Space + Drag** / Hand panning, clipboard paste (**⌘V / Ctrl+V**), and multi-file batch queue with folder export.
- [x] **Interactive Palette & Cleanup Editor**: Swatch re-coloring, similar-color merging, click-to-hide/restore shapes, Undo/Reset, and one-click Figma-ready SVG copy.
- [x] **Linear & Radial Gradient Recovery**: Native `<linearGradient>` and `<radialGradient>` scene graph support and raster-validated gradient recovery.
- [x] **Multi-Format Vector Export**: Pure-Rust **PDF 1.4**, **EPSF-3.0**, and **AutoCAD DXF** export across Desktop, WebAssembly, and CLI.
- [x] **Headless CLI (`vectorlab-cli`)**: Single-file and recursive batch conversion with JSON diagnostics.
- [x] **Cross-Platform Desktop Releases**: Universal packaging workflow for macOS (Apple Silicon & Intel), Linux, and Windows.
- [x] **WebAssembly Core & Browser Local Mode**: Feature-gated `wasm32-unknown-unknown` core (`crates/vectorlab-wasm`) and automated GitHub Pages browser demo.
- [x] **Offline Figma Plugin**: Zero-network WebAssembly Figma plugin in [`plugins/figma/`](plugins/figma/README.md).

---

## Future Exploration

### 1. Advanced Paint & Color Semantics
- **Mesh & Conical Gradients**: High-order patch mesh fitting for complex continuous-tone illustrations.
- **Variable-Width Artistic Strokes**: Pressure profile modeling and spine-based skeletal reconstruction for calligraphic and tapered strokes.
- **CMYK / Spot Color Export Profiles**: Print-production color profiles for PDF and EPS exports.

### 2. Extended Geometry & Curve Reconstruction
- **Higher-Order Semantic Primitives**: Direct recognition and fitting of stars, rounded trapezoids, capsules, and concentric rings.
- **Global Constraint Solving**: Non-linear least-squares joint optimization across multi-shape boundary clusters (co-linearity, concentricity, tangent continuity).

### 3. Inverse Graphics & Compositing
- **Blend Modes & Multi-Layer Compositing**: Recognition of Multiply, Screen, Overlay, and Darken compositing interactions, plus vector approximations for drop shadows and glows.
- **Nested Clip Paths & Alpha Masks**: Analytical boundary intersection for deep clip path topologies.

### 4. Additional Integrations & Acceleration
- **Adobe Illustrator / Affinity Designer Extensions**: Direct vector insertion plugins for additional design tools.
- **GPU / SIMD Acceleration**: Compute shaders and SIMD vectorization for high-resolution distance transforms and raster diff validation.
