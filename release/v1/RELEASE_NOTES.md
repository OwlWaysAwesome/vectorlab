# VectorLab 1.0 — Release Notes

VectorLab is a native macOS desktop tool that converts raster artwork into clean, scalable, mathematically sound SVG geometry. It runs completely offline and processes every image locally on your device without cloud services or external network requests.

---

## Highlights

- **Local & Private Execution**: Processing runs entirely on your Mac using native Apple Silicon code. Zero telemetry, zero cloud uploads, 100% offline.
- **Genuine Editable SVG**: Generates semantic geometric primitives (`<circle>`, `<rect>`, `<polygon>`, `<path>`) with finite coordinates and normalized viewBoxes. Output never embeds base64 raster `<image>` tags.
- **Robust Alpha & Transparency Handling**: Safely handles transparent and semi-transparent artwork with dedicated background scaffolding separation and zero matte fringing.
- **Low-Resolution Icon Recovery**: Reconstructs crisp vector shapes from pixelated 16×16 and 32×32 icons using apparent-grid analysis and contour stabilization.
- **Semantic Primitive & Curve Fitting**: Automatically recognizes geometric shapes (circles, ellipses, rectangles, polygons) and fits smooth Bézier curves with preserved corners and cusps.
- **Interactive Comparison Workspace**: Draggable split comparison slider, 50%–800% zoom, centered navigation, and native macOS trackpad pinch gestures.
- **In-Memory Difference Visualization**: Instantly toggle between Absolute, Amplified, and Edge difference maps to inspect vector accuracy against the source image.
- **Three Processing Modes**:
  - **Fast**: High-speed conversion for simple graphics.
  - **Balanced** *(Recommended)*: Optimal balance of visual fidelity, clean geometry, and compact node count.
  - **Max Precision**: Additional validated candidate search and adaptive error refinement for intricate artwork.
- **Seamless Export & Clipboard**: Native macOS save dialog for SVG files plus one-click "Copy SVG" for direct pasting into Figma, Illustrator, or code editors.

---

## Supported Formats

- **PNG**: 8-bit RGBA, 8-bit RGB, Grayscale, Indexed Palette
- **JPEG**: Standard and highly compressed JPEG images
- **WebP**: Lossless and lossy WebP graphics
- **BMP**: Standard uncompressed bitmap images
- **File Size**: Supports assets up to 64 MB

---

## Platform Requirements

- **Operating System**: macOS 13.0 (Ventura) or newer
- **Architecture**: Apple Silicon (M1, M2, M3, M4 or newer / arm64)

---

## Known Limitations

VectorLab 1.0 is engineered specifically for graphic artwork, emblems, line art, and icons. It is **not designed for**:

- Continuous-tone photographs
- Complex multi-stop color gradients
- Detailed painterly textures or brush strokes
- Soft blurred shadows, glows, or depth-of-field effects
- Variable-width calligraphic strokes
