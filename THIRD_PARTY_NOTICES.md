# VectorLab — Third-Party Notices & Licenses

VectorLab relies on open-source software libraries and frameworks. This document summarizes direct runtime dependencies, their purpose, and their published license identifiers as declared in their package metadata.

This document is provided for informational purposes only and does not constitute a legal opinion.

---

## Direct Rust Runtime Dependencies

| Package | Version | License | Primary Purpose |
| :--- | :--- | :--- | :--- |
| **base64** | 0.23.x | MIT OR Apache-2.0 | Base64 encoding for compact IPC and in-memory difference maps |
| **image** | 0.25.x | MIT OR Apache-2.0 | In-memory decoding of PNG, JPEG, WebP, and BMP rasters |
| **resvg** | 0.49.x | MPL-2.0 (Mozilla Public License 2.0) | High-accuracy deterministic SVG rasterization for fidelity gates |
| **roxmltree** | 0.20.x | MIT OR Apache-2.0 | Read-only XML parsing for SVG document tree structure |
| **serde** | 1.0.x | MIT OR Apache-2.0 | Serialization / deserialization framework |
| **serde_json** | 1.0.x | MIT OR Apache-2.0 | JSON encoding for IPC requests, CLI output, and diagnostics |
| **sha2** | 0.11.x | MIT OR Apache-2.0 | Cryptographic hashing for asset provenance and cache keys |
| **svgtypes** | 0.16.x | MIT OR Apache-2.0 | Parsing and formatting SVG types, paths, transforms, and colors |
| **tauri** | 2.x | Apache-2.0 OR MIT | Cross-platform desktop application runtime and window management (desktop feature) |
| **tauri-plugin-dialog** | 2.x | Apache-2.0 OR MIT | Native open and save file dialog integration (desktop feature) |
| **vtracer** | 0.6.x | MIT | Core contour tracing and polygon boundary extraction engine |
| **wasm-bindgen** | 0.2.x | MIT OR Apache-2.0 | Rust-to-JavaScript bindings for the browser & Figma WebAssembly build (`crates/vectorlab-wasm`) |

### Note on MPL-2.0 (`resvg`)
The `resvg` library is distributed under the Mozilla Public License, v. 2.0. VectorLab consumes `resvg` as an unmodified external library dependency without altering its source files. The source code of `resvg` is maintained independently by its authors at [https://github.com/RazrFalcon/resvg](https://github.com/RazrFalcon/resvg).

---

## Direct Frontend Runtime Dependencies

| Package | Version | License | Primary Purpose |
| :--- | :--- | :--- | :--- |
| **react** | 19.x | MIT | User interface rendering and state management |
| **react-dom** | 19.x | MIT | React DOM bindings for desktop webview and browser demo |
| **@tauri-apps/api** | 2.x | MIT OR Apache-2.0 | Frontend IPC communication with Rust backend |
| **@tauri-apps/plugin-dialog** | 2.x | MIT OR Apache-2.0 | Frontend bindings for native file dialogs |
| **lucide-react** | 0.542.x | ISC | UI iconography (clean vector icons) |

---

## Typography

VectorLab relies exclusively on native system font stacks:
`-apple-system, BlinkMacSystemFont, "SF Pro Text", "SF Pro Display", Inter, "Segoe UI", sans-serif`.
No external proprietary web fonts are bundled into the binary distribution.

---

## Benchmark Dataset Assets

VectorLab's internal benchmark suite incorporates publicly available reference graphics under their respective permissive licenses:
- **Open Iconic**: Copyright (c) 2014 Waybury, licensed under the MIT License ([https://github.com/iconic/open-iconic](https://github.com/iconic/open-iconic)).
- **Twemoji**: Copyright Twitter, Inc. and other contributors, licensed under CC-BY 4.0 ([https://github.com/jdecked/twemoji](https://github.com/jdecked/twemoji)).
- **OpenMoji**: Designed by OpenMoji, the open-source emoji and icon project, licensed under CC BY-SA 4.0 ([https://github.com/hfg-gmuend/openmoji](https://github.com/hfg-gmuend/openmoji)).
- Synthetic geometry fixtures in `fixtures/` and `benchmarks/m16/` are project-authored for VectorLab regression testing.
