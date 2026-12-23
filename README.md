# VectorLab

> Local, deterministic raster-to-vector reconstruction for logos, icons, flat graphics, and line art—available as a cross-platform desktop app, headless CLI, browser WebAssembly demo, and offline Figma plugin.

---

## Overview

VectorLab converts raster images (PNG, JPEG, WebP, BMP) into clean, editable vector geometry (**SVG, PDF, EPS, DXF**) using deterministic computer vision, contour analysis, Bézier curve fitting, and computational geometry solvers.

- **100% local and offline**: Runs entirely on-device (native Rust desktop binary, CLI, or in-browser WebAssembly) with zero cloud calls, external APIs, or telemetry.
- **No generative AI hallucinations**: Recovers genuine geometric primitives, sharp corners, strokes, gradients, and exact topology directly from raster evidence.
- **Strict vector validation**: Generated SVG output is validated to contain zero embedded raster `<image>` tags, scripts, or unsafe URIs.

Live browser WebAssembly demo (GitHub Pages): **https://owlwaysawesome.github.io/vectorlab/**

---

## Features

### Reconstruction Engine
- **Semantic primitive recovery**: Fits mathematical `<circle>`, `<ellipse>`, `<rect>`, rounded rectangles, and regular polygons directly from raster evidence.
- **Curvature-continuous Bézier fitting**: Smooth cubic Bézier simplification with sharp corner preservation and topology-safe hole handling.
- **Linear & radial gradient recovery**: Raster-validated `<linearGradient>` and `<radialGradient>` reconstruction for smooth gradients without stepped banding.
- **Transparency & alpha safety**: Full alpha-channel reconstruction with non-colliding sentinel separation and zero matte bleed.
- **Low-resolution icon recovery**: Subpixel grid analysis and contour stabilization for crisp 16×16 and 32×32 icon reconstruction.
- **Constant-width stroke reconstruction**: Recovers centerline strokes and round/butt end caps with subpixel precision.
- **Structural refinement**: Detects mirror symmetry, shared radii/dimensions, and alignment axes.
- **Three quality modes**:
  - *Fast*: Rapid tracing for clean geometric graphics.
  - *Balanced (Recommended)*: Optimal node reduction, semantic clarity, and fidelity.
  - *Max Precision*: Expanded candidate search and iterative adaptive refinement.

### Desktop & Browser Workspace
- **Interactive inspection overlays**: Draggable split-comparison slider, 50%–800% zoom, **Space + Drag** / Hand tool panning, **Paths** wireframe, **Nodes** anchor/handle overlay, **Regions** bounding overlay, **Geometry** primitive badges, and **Difference** maps (Absolute, Amplified, Edge).
- **Palette & shape cleanup editor**: Re-color palette swatches, merge similar colors, hide/restore individual shapes by clicking directly on the canvas, with full Undo / Reset support.
- **Multi-file batch queue**: Drop or select multiple files, preview each result, and batch-export SVGs to a folder.
- **Clipboard & Figma workflow**: Paste rasters directly (**⌘V / Ctrl+V**) and copy standard or **Figma-ready SVG** (**⌘C / Ctrl+C**).
- **Multi-format export**: Export **SVG**, **PDF 1.4**, **EPSF-3.0**, and **AutoCAD DXF** directly from the UI, CLI, or WebAssembly engine.

---

## Supported Platforms & Targets

| Target | Platforms / Runtime | Entry Point |
| :--- | :--- | :--- |
| **Desktop App** | macOS (Apple Silicon & Intel), Linux, Windows | `npm run tauri dev` / `npx tauri build` |
| **Headless CLI** | macOS, Linux, Windows (`vectorlab-cli`) | `src-tauri/src/bin/vectorlab-cli.rs` |
| **Browser WebAssembly** | Any modern browser (100% client-side) | `crates/vectorlab-wasm` + `npm run build:wasm` |
| **Figma Plugin** | Figma Desktop (`networkAccess: none`) | [`plugins/figma/`](plugins/figma/README.md) |

- **Supported Inputs**: PNG, JPEG/JPG, WebP, BMP
- **Supported Outputs**: SVG, PDF, EPS, DXF

### Ideal Scope
- **Best for**: Logos, brand marks, UI icons, glyphs, flat graphics, badges, constant-width line art, transparent raster assets, and clean linear/radial gradients.
- **Best effort**: Simple flat illustrations.
- **Not designed for**: Continuous-tone photographs, painterly brushwork, complex mesh gradients, blur/drop shadows, noisy organic textures, or variable-width calligraphy.

---

## Quick Start

### Prerequisites
- **Node.js** 20+ (22 recommended) and **npm** 10+
- **Rust** stable toolchain (1.77.2+); add `wasm32-unknown-unknown` target for browser/Figma builds
- **Platform native dependencies**:
  - **macOS**: Xcode Command Line Tools (`xcode-select --install`)
  - **Linux (Ubuntu/Debian)**: `libwebkit2gtk-4.1-dev libgtk-3-dev libssl-dev libayatana-appindicator3-dev librsvg2-dev libxdo-dev pkg-config`
  - **Windows**: Microsoft C++ Build Tools and WebView2

### Run Desktop App
```bash
git clone https://github.com/OwlWaysAwesome/vectorlab.git
cd vectorlab
npm ci
npm run tauri dev
```

### Run Browser WebAssembly Demo Locally
```bash
rustup target add wasm32-unknown-unknown
cargo install wasm-pack
npm run build:wasm
npm run dev
```

### Use the Headless CLI (`vectorlab-cli`)
```bash
# Convert a single image to SVG, PDF, EPS, or DXF
cargo run --release --manifest-path src-tauri/Cargo.toml --bin vectorlab-cli -- logo.png -o logo.svg
cargo run --release --manifest-path src-tauri/Cargo.toml --bin vectorlab-cli -- logo.png -o logo.pdf --format pdf

# Batch-convert a directory recursively with JSON summary output
cargo run --release --manifest-path src-tauri/Cargo.toml --bin vectorlab-cli -- ./icons --out-dir ./svgs --recursive --format svg --mode balanced --json
```

Run `vectorlab-cli --help` for all options (`--format`, `--mode`, `--preset`, `--background`, `--symmetry`, `--color-precision`, `--overwrite`, `--json`).

---

## Keyboard Shortcuts

| Shortcut | Action |
| :--- | :--- |
| **⌘O / Ctrl+O** | Open image(s) |
| **⌘V / Ctrl+V** | Paste image from clipboard |
| **⌘E / Ctrl+E** | Export vector |
| **⌘C / Ctrl+C** | Copy SVG to clipboard |
| **⌘+ / Ctrl+=** | Zoom in |
| **⌘- / Ctrl-** | Zoom out |
| **⌘0 / Ctrl+0** | Reset zoom |
| **Space + Drag** | Pan canvas |

---

## Repository Structure

```text
vectorlab/
├── src/                        # React + TypeScript UI (desktop & browser WASM)
├── src-tauri/                  # Deterministic Rust reconstruction core, Tauri desktop app, and vectorlab-cli
├── crates/vectorlab-wasm/      # WebAssembly (wasm-bindgen) wrapper for browser & Figma
├── plugins/figma/              # Offline Figma plugin (manifest, worker, UI)
├── docs/                       # Architecture, benchmark methodology, and reproducible visual showcase
├── benchmarks/                 # 170-case evaluation corpus (m16/m18) and analysis scripts
├── fixtures/                   # Synthetic unit-test fixtures and reference SVGs
├── samples/                    # Sample raster assets for quick testing
├── release/v1/                 # Historical v1.0.0 release metadata, QA, and publication records
└── .github/workflows/          # CI (macOS + Linux + WASM), GitHub Pages demo, and cross-platform Release
```

---

## Verification & Testing

```bash
# Frontend security audit, tests (Vitest), and production build
npm audit --audit-level=high
npm test
npm run build

# Rust formatting, checks, and tests (native + CLI)
cargo fmt --check --manifest-path src-tauri/Cargo.toml
cargo fmt --check --manifest-path crates/vectorlab-wasm/Cargo.toml
cargo check --all-targets --manifest-path src-tauri/Cargo.toml
cargo test --manifest-path src-tauri/Cargo.toml

# WebAssembly target & bindings verification
cargo check --manifest-path src-tauri/Cargo.toml --no-default-features --lib --target wasm32-unknown-unknown
cargo check --manifest-path crates/vectorlab-wasm/Cargo.toml --target wasm32-unknown-unknown
cargo test --manifest-path crates/vectorlab-wasm/Cargo.toml

# Benchmark evaluation harness check
cargo check --manifest-path benchmarks/m16/evaluation/Cargo.toml
```

---

## Evaluation & Visual Showcase

VectorLab is verified against an internal 170-case corpus covering icons, logos, low-resolution assets, transparency, and complex geometry (**510 / 510** valid SVGs, **0** embedded raster outputs, **0** sentinel contaminations, **0** Max Precision regressions).

- [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) — Multi-stage deterministic pipeline and module layout
- [`docs/BENCHMARKS.md`](docs/BENCHMARKS.md) — Benchmark corpus methodology and metrics
- [`docs/SHOWCASE.md`](docs/SHOWCASE.md) — Reproducible side-by-side comparisons (`VectorLab` vs. raw VTracer, plus PDF/EPS/DXF export sizes)
- [`ROADMAP.md`](ROADMAP.md) — Completed milestones and future research directions

---

## Production Packaging

```bash
npx tauri build
```

Tagging a release (`v*.*.*`) runs [`.github/workflows/release.yml`](.github/workflows/release.yml) to build draft cross-platform desktop installers (macOS arm64/x64, Linux, Windows) and `vectorlab-cli` archives.

---

## Contributing & Security

- Contributions, bug reports, and feedback are welcome—see [`CONTRIBUTING.md`](CONTRIBUTING.md).
- To report a security vulnerability privately, see [`SECURITY.md`](SECURITY.md).

---

## License

VectorLab is source-available under the **Apache License 2.0**, subject to the **Commons Clause License Condition v1.0**.

- Personal, educational, professional, and internal commercial/company use and modification are allowed.
- Selling VectorLab itself, or a product/service whose value derives entirely or substantially from VectorLab's functionality, is restricted by the Commons Clause.

See [`LICENSE`](LICENSE) for the complete governing terms and [`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md) for third-party dependency licenses.
