# VectorLab Architecture

VectorLab is designed around a deterministic, multi-stage reconstruction pipeline that transforms raster images into clean, editable vector geometry.

```
Raster Input (PNG / JPEG / WebP / BMP)
  │
  ▼
1. Preprocessing & Transparency Analysis
  │
  ▼
2. Boundary Tracing & Contour Extraction
  │
  ▼
3. Scene Graph Construction
  │
  ▼
4. Semantic Shape Reconstruction (Primitives)
  │
  ▼
5. Curve Simplification & Bézier Fitting
  │
  ▼
6. Paint & Stroke Reconstruction
  │
  ▼
7. Structural Refinement & Symmetry Alignment
  │
  ▼
8. Adaptive Refinement & Error Validation
  │
  ▼
SVG Document Generation
```

---

## 1. Preprocessing & Transparency Analysis

- **Format Decoding**: Input raster bytes (PNG, JPEG, WebP, BMP) are decoded into raw 8-bit RGBA pixel buffers in memory using the `image` crate.
- **Transparency Detection**: If the raster contains an alpha channel, VectorLab analyzes transparent and semi-transparent regions.
- **Sentinel Background**: To feed existing boundary tracing engines that expect opaque inputs, a non-colliding sentinel color is determined from color histograms and applied to transparent pixels.
- **Pseudo-Alpha & Matting**: For opaque images with solid white/black backgrounds, background segmentation detects background pixels while preserving foreground edge anti-aliasing.

## 2. Boundary Tracing & Contour Extraction

- Initial polygon contours and color segmentation regions are traced using `vtracer`.
- The output consists of raw polygon paths segmented by quantized color regions.

## 3. Scene Graph Construction

- Raw paths and boundaries are parsed into an internal `VectorDocument` scene graph (`src-tauri/src/svg/scene.rs`).
- The scene graph maintains node hierarchy, bounding boxes, fill colors, stroke properties, and parent-child occlusion order.

## 4. Semantic Shape Reconstruction

- **Primitive Fitting**: Boundary contours are evaluated against mathematical primitive models:
  - **Circles & Ellipses**: Direct algebraic and geometric least-squares circle and ellipse fitting.
  - **Rectangles & Rounded Rectangles**: Bounding box orthogonality testing and corner radius extraction.
  - **Regular Polygons**: Vertex clustering and angle uniformity validation.
- When fitting residuals fall below strict tolerance thresholds, the raw contour is replaced with a clean, semantic SVG primitive element (`<circle>`, `<rect>`, `<polygon>`).

## 5. Curve Simplification & Bézier Fitting

- Non-primitive contours undergo curvature analysis and corner detection.
- Sharp corners are preserved based on corner angle thresholds.
- Smooth contour segments are approximated with curvature-continuous cubic Bézier segments (`<path d="...">`).

## 6. Paint & Stroke Reconstruction

- **Sentinel Removal**: The temporary sentinel background color applied during preprocessing is safely removed. An edge safety audit ensures that foreground geometry does not leak into transparent regions.
- **Stroke Inference**: Parallel contour pairs with uniform separation are identified and converted into clean centerline paths with constant stroke width and round/butt end caps.
- **Color Preservation**: Original input color values are preserved without color drift.

## 7. Structural Refinement & Symmetry Alignment

- **Symmetry Detection**: Geometry is tested for vertical, horizontal, and diagonal mirror symmetry.
- **Shared Dimensions**: Near-identical radii, widths, and heights across different elements are snapped to uniform values.
- **Alignment & Snapping**: Coordinates within subpixel tolerance of major alignment axes are snapped to reduce visual noise.

## 8. Adaptive Refinement & Validation

- **Validation Gate**: The candidate vector document is rasterized using `resvg` and compared directly against the source raster using a subpixel L*a*b* color distance metric.
- **Raster Fidelity Score**: A quantitative fidelity metric (0–100%) determines whether candidate optimizations preserve visual appearance. Any candidate that introduces topology corruptions or degrades fidelity is rejected.
- **Adaptive Precision**: In Max Precision mode, candidate search spaces are expanded and targeted error patches are iteratively refined.
- **Strict SVG Guarantee**: The final output is serialized into valid XML SVG and verified to contain zero `<image>` or base64 raster fallback tags.
