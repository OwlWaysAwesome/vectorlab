# Changelog

All notable user-facing changes to **VectorLab** will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

---

## [Unreleased]

### Added
- **Interactive Inspection Overlays**: Added production **Paths** wireframe, **Nodes** anchor/handle overlay, **Regions** bounding overlay, and **Geometry** primitive badges, plus **Space + Drag** / Hand tool panning.
- **Clipboard & Batch Workflows**: Added clipboard image paste (**⌘V / Ctrl+V**), multi-file drop/selection batch queue, and batch SVG folder export (`export_svg_batch`).
- **Interactive Palette & Cleanup Editor**: Re-color palette swatches, merge similar colors, hide/restore individual shapes by clicking directly on the canvas, with Undo/Reset and one-click **Figma-ready SVG** copy.
- **Linear & Radial Gradient Recovery**: Native `<linearGradient>` and `<radialGradient>` scene support with raster-validated gradient recovery (`src-tauri/src/appearance/gradient.rs`).
- **Multi-Format Vector Export**: Pure-Rust **PDF 1.4**, **EPSF-3.0**, and **AutoCAD DXF** exporters (`src-tauri/src/svg/export.rs`), available in the desktop app, browser WASM engine, and CLI.
- **Standalone Headless CLI (`vectorlab-cli`)**: Single-file and recursive batch conversion to SVG, PDF, EPS, or DXF with JSON diagnostics output.
- **WebAssembly Core & Browser Local Mode**: Feature-gated desktop runtime (`default = ["desktop"]`) so the core Rust engine compiles cleanly to `wasm32-unknown-unknown` via `crates/vectorlab-wasm`, powering a 100% client-side browser demo deployed to GitHub Pages.
- **Offline Figma Plugin (`plugins/figma/`)**: Zero-network (`allowedDomains: ["none"]`) WebAssembly Figma plugin that vectorizes selected layers or dropped rasters straight into Figma vector nodes.
- **Reproducible Visual Showcase**: Added `vectorlab-showcase` generator and [`docs/SHOWCASE.md`](docs/SHOWCASE.md) side-by-side artifacts.
- **Cross-Platform CI & Releases**: Added Linux CI (`verify-linux` with native + `wasm32` + benchmark checks), GitHub Pages deployment workflow, cross-platform Release workflow (macOS arm64/x64, Linux, Windows), and Dependabot automation.

### Changed
- **Responsive Pipeline IPC**: Added debounced slider updates, generation-based stale-job cancellation, and compact base64 binary transfer over Tauri IPC.
- **Dependency & Toolchain Maintenance**: Upgraded to Vite 8, `@vitejs/plugin-react` 6, `resvg` 0.49, `base64` 0.23, `sha2` 0.11, and Tauri 2.11 / plugin-dialog 2.9.
- **Repository Hygiene**: Untracked auto-generated `src-tauri/gen/schemas/`, archived historical v1.0.0 publication records under `release/v1/`, and synchronized all Cargo lockfiles.

### Security
- **SVG & Export Hardening**: Hardened SVG XSS sanitization (`<script>`, `<foreignObject>`, inline event handlers, dangerous URI schemes) and `export_svg` path/size validation, tightened Tauri CSP, and resolved all npm and Rust security advisories.

---

## [1.0.0] — 2026-09-04

### Added
- **Native Desktop Application**: Initial release of VectorLab for Apple Silicon macOS.
- **Deterministic Reconstruction Engine**: Converts raster graphics (PNG, JPEG, WebP, BMP) into clean, editable SVG geometry using local computer vision and computational geometry.
- **Semantic Primitive Extraction**: Automatically fits circles, ellipses, rectangles, and polygons directly from raster evidence.
- **Transparency & Alpha Safety**: Clean separation of transparent backgrounds with zero sentinel color artifacts or matte fringes.
- **Low-Resolution Icon Mode**: Subpixel grid analysis and contour stabilization for small (≤32 px) pixelated graphics.
- **Structural Cleanup**: Automatic identification of mirror symmetry, equal spacing, shared dimensions, and alignment.
- **Processing Strategies**: Fast, Balanced (default recommended), and Max Precision modes.
- **Comparison Workspace**: Synchronized split-slider comparison, 50%–800% centered zoom, and macOS trackpad pinch gestures.
- **Difference Inspection**: In-memory Absolute, Amplified, and Edge difference map visualization.
- **Workflow Utilities**: Native macOS SVG save dialog (`⌘E`), one-click Copy SVG to clipboard (`⌘C`), and keyboard shortcuts (`⌘O`, `⌘+`, `⌘-`, `⌘0`).
- **Offline & Private**: Runs 100% on-device with zero telemetry or network requirements.
