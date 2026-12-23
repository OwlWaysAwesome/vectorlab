# VectorLab

> VectorLab is a local raster-to-vector reconstruction tool for logos, icons, flat graphics, and line art. It converts raster images into clean, editable SVG geometry using deterministic computer vision and computational geometry.

---

## What it does

VectorLab converts raster images into clean, production-ready SVG vectors. It runs **100% locally and offline** on your Mac.

VectorLab runs locally on your Mac. Images are processed on-device and no cloud service is required.

Rather than relying on generative AI or simple boundary tracing, VectorLab combines deterministic computer vision, contour analysis, Bézier curve fitting, and computational geometry solvers to recover genuine geometric shapes while preserving topology, sharp corners, and subpixel fidelity.

---

## Features

- **Local/offline processing**: All processing executes on-device without cloud calls, external APIs, or telemetry.
- **Editable SVG output**: Produces standards-compliant, human-readable vector paths and semantic primitives.
- **Semantic primitive recovery**: Automatically detects and fits mathematical circles, ellipses, rectangles, and polygons.
- **Bézier reconstruction**: Smooth, curvature-continuous cubic Bézier fitting with sharp corner angle detection.
- **Transparency-aware reconstruction**: Full alpha channel support with guaranteed sentinel background removal and zero matte bleed.
- **Low-resolution icon recovery**: Grid analysis and contour stabilization reconstruct crisp vectors even from 16×16 and 32×32 pixel icons.
- **Constant-width stroke reconstruction**: Recovers clean stroke geometry and round-cap centerlines with subpixel accuracy.
- **Structural geometry cleanup**: Discovers and aligns mirror symmetry axes, shared dimensions, and alignment relationships.
- **Fast / Balanced / Max Precision modes**:
  - *Fast*: Quick conversion for simple geometric graphics.
  - *Balanced (Recommended)*: Optimal balance of clean geometry, low node count, and fidelity.
  - *Max Precision*: Extended candidate search and adaptive refinement for intricate artwork.
- **Original/vector comparison**: Interactive draggable split-slider comparison and 50%–800% zoom.
- **Difference view**: In-memory Absolute, Amplified, and Edge difference views to inspect fidelity against the source raster.
- **No embedded raster output**: Generated SVG documents are strictly validated to ensure zero embedded raster `<image>` tags.

---

## Supported Platform

Currently tested:
- Apple Silicon Mac (arm64)
- macOS 13 Ventura or newer

---

## Input & Output

- **Supported Inputs**: PNG, JPEG/JPG, WebP, BMP
- **Supported Output**: SVG (Scalable Vector Graphics)

---

## V1 Scope

### Works Best For
- Logos and brand marks
- Icons and UI glyphs
- Flat graphics and emblems
- Monochrome symbols
- Simple line art and technical badges
- Constant-width strokes and outlines
- Transparent vector-like raster assets

### Best Effort
- Simple flat illustration

### Not Designed For
- Continuous-tone photographs
- Painterly artwork or brush strokes
- Complex multi-stop gradients
- Blur, depth of field, or drop shadows
- Noisy organic textures
- Variable-width calligraphy

---

## Quick Start

### Prerequisites

- macOS 13 Ventura or newer on Apple Silicon
- Apple command-line developer tools (`xcode-select --install`)
- Node.js (v20+ recommended) and npm (v10+ recommended)
- Rust toolchain (stable 1.77+ recommended, target `aarch64-apple-darwin`)

### Clone & Run

```bash
git clone https://github.com/OwlWaysAwesome/vectorlab.git
cd vectorlab
npm install
npm run tauri dev
```

---

## Usage

1. **Open Image**: Drop or select a raster file (PNG, JPEG, WebP, BMP).
2. **Select Mode**: Balanced mode is recommended for general use.
3. **Compare**: Use the split comparison slider or Difference view to inspect vector fidelity.
4. **Export**: Export clean SVG to disk or copy directly to your clipboard.

### Keyboard Shortcuts

| Shortcut | Action |
| :--- | :--- |
| **⌘O** | Open image |
| **⌘E** | Export SVG |
| **⌘C** | Copy SVG to clipboard |
| **⌘+** / **⌘=** | Zoom in |
| **⌘-** | Zoom out |
| **⌘0** | Fit artwork to view |

---

## Production Build

To build the native macOS desktop application:

```bash
# Package native macOS .app and .dmg
npx tauri build
```

The resulting release packages appear in:
- App bundle: `src-tauri/target/release/bundle/macos/VectorLab.app`
- Disk image: `src-tauri/target/release/bundle/dmg/VectorLab_1.0.0_aarch64.dmg`

---

## Verification & Testing

VectorLab includes comprehensive test suites across both frontend and backend:

```bash
# Frontend test suite (Vitest)
npm test

# Frontend production bundle validation
npm run build

# Rust unit and integration tests (143 tests)
cargo test --manifest-path src-tauri/Cargo.toml

# Rust formatting and target checks
cargo fmt --check --manifest-path src-tauri/Cargo.toml
cargo check --all-targets --manifest-path src-tauri/Cargo.toml
```

---

## Internal Evaluation

VectorLab 1.0.0 was evaluated against an internal 170-case corpus representing icons, logos, low-resolution assets, transparency, and complex geometry:

- **170** raster test cases across multiple degradation and resolution profiles
- **510** evaluated SVG outputs (Fast, Balanced, Max Precision)
- **510 / 510** valid SVG documents
- **0** embedded raster outputs
- **0** known topology regressions
- **0** sentinel color contaminations
- **Max Precision**: 0 regressions versus Balanced mode

See [`docs/BENCHMARKS.md`](docs/BENCHMARKS.md) for full benchmark methodology and detailed metrics.

---

## Architecture

For an overview of the deterministic reconstruction pipeline, see [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md).

---

## Contributing

Contributions, bug reports, and feedback are welcome! See [`CONTRIBUTING.md`](CONTRIBUTING.md) for contribution guidelines and testing requirements.

---

## License

VectorLab is source-available under the Apache License 2.0, subject to the Commons Clause License Condition v1.0.

You may use and modify VectorLab for personal, educational, professional, and internal business purposes. Businesses are welcome to use VectorLab.

The Commons Clause restricts selling VectorLab itself, or a product/service whose value derives entirely or substantially from VectorLab's functionality.

See `LICENSE` for the complete governing terms.

Third-party components retain their respective licenses; see `THIRD_PARTY_NOTICES.md`.

Commercial and company use is allowed. The restriction applies to selling VectorLab itself as defined by the Commons Clause.

The summary above is provided for convenience. The LICENSE file contains the governing terms.
