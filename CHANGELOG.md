# Changelog

All notable user-facing changes to **VectorLab** will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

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
