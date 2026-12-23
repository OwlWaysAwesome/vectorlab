# VectorLab Architecture

VectorLab is built around a deterministic, multi-stage Rust reconstruction engine (`src-tauri/src/`) that runs identically across four targets: the **Tauri desktop application**, the **headless CLI** (`vectorlab-cli`), the **WebAssembly browser build** (`crates/vectorlab-wasm`), and the **offline Figma plugin** (`plugins/figma/`).

```text
Raster Input (PNG / JPEG / WebP / BMP)
  │
  ▼
1. Preprocessing & Transparency Analysis       (src-tauri/src/pretrace/)
  │
  ▼
2. Boundary Tracing & Contour Extraction       (src-tauri/src/vectorization/)
  │
  ▼
3. Scene Graph Construction                    (src-tauri/src/svg/scene.rs)
  │
  ▼
4. Semantic Shape Reconstruction               (src-tauri/src/semantic/)
  │
  ▼
5. Curve Simplification & Bézier Fitting       (src-tauri/src/simplify/)
  │
  ▼
6. Appearance, Stroke & Gradient Recovery      (src-tauri/src/appearance/)
  │
  ▼
7. Structural Refinement & Symmetry Alignment  (src-tauri/src/structure/)
  │
  ▼
8. Adaptive Refinement & Validation Gate       (src-tauri/src/adaptive.rs, validation/)
  │
  ▼
SVG Validation & Multi-Format Export           (src-tauri/src/svg/{validation,export}.rs)
  ├── SVG (standard & Figma-ready, plus interactive cleanup in src/utils/svgEdit.ts)
  ├── PDF 1.4
  ├── EPSF-3.0
  └── AutoCAD DXF
```

---

## 1. Preprocessing & Transparency Analysis

- **Format Decoding**: Input raster bytes (PNG, JPEG, WebP, BMP) are decoded in memory into 8-bit RGBA buffers via `image`.
- **Transparency Detection & Sentinel Separation**: When alpha is present, VectorLab computes a non-colliding sentinel background color from the color histogram so boundary tracing preserves anti-aliased edges without matte bleed.
- **Low-Resolution Icon Stabilization**: Small pixelated assets (≤32 px) pass through `src-tauri/src/lowres/` for subpixel grid analysis and contour stabilization.

## 2. Boundary Tracing & Contour Extraction

- Initial color-segmented contours are extracted deterministically using `vtracer` and normalized into clean polygon boundaries.

## 3. Scene Graph Construction

- Raw paths are parsed into a typed `VectorDocument` scene graph (`src-tauri/src/svg/scene.rs`) capturing element geometry, transforms, fill/stroke paint (solid colors plus `<linearGradient>` / `<radialGradient>` definitions), fill rules, and draw order.

## 4. Semantic Shape Reconstruction

- Boundary contours are evaluated against analytical models (`src-tauri/src/semantic/`):
  - **Circles & Ellipses**: Algebraic and geometric least-squares fitting.
  - **Rectangles & Rounded Rectangles**: Orthogonality testing and corner-radius extraction.
  - **Regular Polygons**: Vertex clustering and angle uniformity checks.
- Contours whose residuals stay below strict tolerances are replaced with semantic primitives (`<circle>`, `<ellipse>`, `<rect>`, `<polygon>`).

## 5. Curve Simplification & Bézier Fitting

- Non-primitive paths undergo curvature and corner analysis (`src-tauri/src/simplify/`), preserving sharp corners and nested hole topology (`evenodd` / winding) while fitting smooth cubic Bézier curves.

## 6. Appearance, Stroke & Gradient Recovery

- **Sentinel Removal**: Temporary sentinel layers are stripped and audited against transparent leakage.
- **Stroke Inference** (`src-tauri/src/appearance/stroke.rs`): Parallel contour pairs with uniform thickness are converted into centerline strokes with constant stroke width and end caps.
- **Gradient Recovery** (`src-tauri/src/appearance/gradient.rs`): Smooth linear and radial color ramps are fitted analytically and accepted only when raster validation confirms equal or better fidelity than flat color bands.

## 7. Structural Refinement & Symmetry Alignment

- Detects vertical, horizontal, and diagonal mirror symmetry, equal spacing, shared radii/dimensions, and alignment axes (`src-tauri/src/structure/`).

## 8. Adaptive Refinement & Validation Gate

- Candidate documents are rasterized in memory via `resvg` and scored against the source raster using perceptual L*a*b*, alpha, and edge metrics (`src-tauri/src/validation/`).
- Any candidate that regresses fidelity or corrupts topology is automatically rejected.
- In **Max Precision** mode, `src-tauri/src/adaptive.rs` performs targeted refinement over high-error patches.

## 9. Validation, Multi-Format Export & Runtime Targets

- **Strict SVG Security & Purity** (`src-tauri/src/svg/validation.rs`, `src/utils/svg.ts`): Rejects `<image>`, `<script>`, `<foreignObject>`, inline `on*` event handlers, and unsafe URI schemes.
- **Pure-Rust Vector Exporters** (`src-tauri/src/svg/export.rs`): Serializes validated SVG scenes to **PDF 1.4**, **EPSF-3.0**, and **AutoCAD DXF** with zero external binary dependencies.
- **Desktop vs. WebAssembly Core Split**:
  - `src-tauri/Cargo.toml` gates Tauri behind the `desktop` default feature and abstracts wall-clock timing via `src-tauri/src/timing.rs`.
  - `crates/vectorlab-wasm` depends on `vectorlab` with `default-features = false`, exposing `vectorize_image_json` and `export_vector_bytes` to the browser (`src/utils/engine.ts`) and the offline Figma plugin (`plugins/figma/`).
- **Interactive Frontend Cleanup** (`src/utils/svgEdit.ts`): Supports palette re-coloring, color merging, shape visibility toggles with Undo/Reset, and Figma-ready SVG normalization directly in the UI.
