# VectorLab benchmarks

Run the deterministic reference comparison with:

```sh
cargo run --manifest-path src-tauri/Cargo.toml --bin vectorlab-bench
```

Each reference PNG is rendered from its paired SVG with the same resvg pipeline used by validation. The report covers the known reference, typed VTracer baseline, semantic reconstruction, topology-safe simplification, appearance/compositing reconstruction, and the final structural-intent pass. Structural diagnostics include relation type, confidence, residual, raster delta, accepted group counts, and discovery/matching/fitting/raster timings.

Generated raw tracer and final artifacts use distinct `-vtracer.svg` and `-vectorlab.svg` names so detector fixtures cannot be overwritten by final output. Pass one or more substrings after `--` to benchmark selected fixtures only.

Additional positive and negative fixtures live in `fixtures/references`. Semantic fixtures cover ellipses, rotated and rounded rectangles, polygons, an organic near-circle, an irregular quadrilateral, a partial arc, and a circle with a hole. Milestone 6 adds 15 freeform cases covering smooth open and closed curves, an organic blob, heart cusp, teardrop, narrow crescent tips, wave, compound rings, multiple holes, nested hole/island topology, thin cutouts, mixed straight/curved geometry, a small loop, a figure eight, and a low-resolution icon. Milestone 7 adds 10 alpha fixtures and 15 stroke fixtures. Milestone 8 adds 15 exact compositing references plus hidden-layer, gradient, blend-mode, and dense-stack negatives covering transparent and colored backgrounds, ordering, strokes, nested geometry, exclusive-area limits, and alpha conditioning.
