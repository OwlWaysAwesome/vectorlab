# VectorLab — Visual & Metric Showcase

Reproducible side-by-side comparison generated directly by `cargo run --release --manifest-path src-tauri/Cargo.toml --bin vectorlab-showcase`.

| Asset | Resolution | Raw VTracer Fidelity | VectorLab Fidelity | Raw Nodes → VectorLab Nodes | SVG Bytes (Raw → VectorLab) | PDF / EPS / DXF |
|---|---:|---:|---:|---:|---:|---:|
| `circle-mark` | 128×128 | 99.75% | **99.75%** | 13 → **4** | 594 B → **282 B** | 843 B / 675 B / 1349 B |
| `lowres-diamond` | 32×32 | 99.69% | **99.69%** | 10 → **9** | 419 B → **351 B** | 822 B / 652 B / 1306 B |
| `transparent-glyph` | 64×64 | 98.88% | **99.21%** | 16 → **0** | 663 B → **254 B** | 746 B / 549 B / 1203 B |
| `gradient-card` | 96×96 | 99.65% | **99.65%** | 95 → **38** | 3260 B → **2681 B** | 2058 B / 3146 B / 1365 B |

## Generated Artifacts

Each showcase case writes both `docs/showcase/<name>-vtracer.svg` (baseline) and `docs/showcase/<name>-vectorlab.svg` (VectorLab Balanced) for direct inspection in Figma, Illustrator, or any browser.
