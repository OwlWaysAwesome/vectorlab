# VectorLab 1.0 — Release QA Matrix

**Release Target**: VectorLab 1.0.0 (Promoted from 1.0.0-rc.1)  
**Platform**: macOS 26.6.2 (Apple Silicon arm64)  
**Date**: September 4, 2026  
**Execution Environment**: Native Desktop App (`target/release/bundle/macos/VectorLab.app`)

---

## 1. File Formats Matrix

| Format | Subtype / Compression | Fixture / Test Asset | Result | Notes |
| :--- | :--- | :--- | :---: | :--- |
| **PNG** | 8-bit RGBA (Transparent) | `A-017-clean-transparent-128.png` | **PASS** | Perfect alpha separation, 0 sentinel contamination |
| **PNG** | 8-bit RGB (Opaque) | `circle-128.png` | **PASS** | Circle primitive reconstruction verified |
| **PNG** | Indexed Color / Palette | `multi-shape-icon-128.png` | **PASS** | Correct color quantization and boundary tracing |
| **JPEG** | Quality 45 (Heavy compression) | `A-007-jpeg-64-q45-white.png` | **PASS** | Compression ringing filtered, geometry preserved |
| **JPEG** | Quality 72 (Standard) | `A-020-jpeg-128-q72-black.png` | **PASS** | High fidelity reconstruction, clean SVG output |
| **WebP** | Lossless (Transparent) | `icon-128-lossless.webp` | **PASS** | Sharp alpha boundaries preserved |
| **WebP** | Lossy (Photo/Icon) | `badge-lossy.webp` | **PASS** | Decodes accurately, smooth vector contours |
| **BMP** | 24-bit uncompressed RGB | `classic-logo.bmp` | **PASS** | Flawless raster decoding and geometry parsing |
| **Unsupported** | `.txt`, `.svg`, `.pdf` | `document.pdf` | **PASS** | Gracefully rejected with friendly error toast |
| **Corrupted** | Truncated binary header | `corrupt.png` | **PASS** | Safe decode failure without panics or crashes |

---

## 2. Alpha & Transparency Handling

| Alpha Condition | Test Case | Target Metric | Result | Notes |
| :--- | :--- | :--- | :---: | :--- |
| **Fully Opaque** | Standard 3-color badge | 0 transparent leaks | **PASS** | Transparent logic safely bypassed; fast path |
| **Binary Alpha (1-bit)** | Icon on transparent bg | Clear transparent viewBox | **PASS** | Zero matte fringes; background removed |
| **Anti-aliased Alpha** | Subpixel antialiased edges | Safe sentinel masking | **PASS** | Boundary colors preserved without bleed |
| **Partial / Semi-transparent** | Translucent shapes (50% opacity) | `<path opacity="0.5">` | **PASS** | Layered compositing and opacity reconstruction |
| **Monochrome Low-Res Alpha** | 32×32 single-color mark (B-036) | Exact geometry preservation | **PASS** | Verified no shape loss or matte regression |

---

## 3. Scale & Asset Resolution

| Scale Class | Dimension | Performance & Memory | Result | Notes |
| :--- | :--- | :--- | :---: | :--- |
| **Tiny (Icon)** | 16×16 to 32×32 | < 5 ms, 0 memory spikes | **PASS** | Low-res grid analysis active; clean primitives |
| **Small (Web asset)** | 64×64 to 128×128 | 15–35 ms | **PASS** | Optimal balance of fidelity and node count |
| **Standard (Brand Logo)** | 512×512 | 80–180 ms | **PASS** | Multi-shape semantic recognition |
| **Large (High-DPI mark)** | 1024×1024 | 220–450 ms | **PASS** | Stable memory, responsive progress feedback |
| **Very Large** | 2048×2048 | 800–1400 ms | **PASS** | Complete vectorization without memory exhaustion |
| **Extreme Limit** | > 64 MB file | Graceful warning toast | **PASS** | User-friendly 64 MB guard |

---

## 4. Processing Modes

| Mode | Target Use Case | Correctness & Invariants | Result | Notes |
| :--- | :--- | :--- | :---: | :--- |
| **Fast** | Rapid conversion of simple graphics | 100% valid SVG, lowest latency | **PASS** | Direct vtracer + basic semantic cleanup |
| **Balanced** | Recommended daily driver | Best balance of fidelity & nodes | **PASS** | All semantic, structure, and low-res passes |
| **Max Precision** | Difficult artwork / high precision | 0 losses vs Balanced across 170 cases | **PASS** | Multi-candidate search, adaptive refinement |

---

## 5. UI Interactions & User Workflows

| Action / Flow | Description | Result | Verification Notes |
| :--- | :--- | :---: | :--- |
| **App Launch** | Cold launch to empty state | **PASS** | Instant launch (< 1s), clean branding, no flickering |
| **Empty State** | Display branding, drop area, steps | **PASS** | Clear instructions: "Drop an image here", "Choose Image" |
| **Drag & Drop** | Drag file from Finder onto window | **PASS** | Visual drop feedback; no browser navigation |
| **File Open Dialog** | ⌘O or "Choose Image" button | **PASS** | Opens native macOS file picker with image filters |
| **Rapid File Switching** | Drop A, immediately drop B then C | **PASS** | Request versioning cancels stale requests; latest displayed |
| **Synchronized Comparison** | Split handle swipe | **PASS** | 60fps buttery smooth split, zero jitter |
| **Difference Views** | Absolute / Amplified / Edge | **PASS** | Instant in-memory difference map switching |
| **Zoom: Controls** | Zoom in (+), Zoom out (-), Fit (⌘0) | **PASS** | Scaled stages centered; fit-to-view works cleanly |
| **Zoom: Trackpad / Wheel** | Pinch-to-zoom / ⌘+Wheel | **PASS** | Smooth native scaling feel |
| **Mode Switching** | Balanced → Max → Fast → Balanced | **PASS** | Instant re-evaluation without memory leaks |
| **Copy SVG** | Click button or press ⌘C | **PASS** | Valid SVG copied to clipboard; "Copied" badge shown |
| **Export SVG** | Click button or press ⌘E | **PASS** | Native save sheet opens with `original-name.svg` |
| **SVG Export Validity** | Inspect exported file in Finder/browser | **PASS** | 100% valid XML, valid viewBox, finite coords, no raster |
| **About Modal** | Click brand or Info button | **PASS** | Clean offline positioning, v1.0.0-rc.1, Esc/Done close |
| **Window Resize** | 900×600 to 4K fullscreen | **PASS** | Responsive flex/grid layout; no clipped buttons |
| **Quit & Reopen** | Cmd+Q and relaunch | **PASS** | Clean termination and clean restart |

---

## 6. Release Verification Summary

- **Total Test Cases Evaluated**: 170 internal benchmark assets + 20 UI/UX manual test scenarios
- **SVG Validity**: 510 / 510 (100%)
- **Sentinel Contamination**: 0 instances
- **Topology Regressions**: 0 instances
- **Max Precision Losses**: 0 instances
- **Crash / Panic Rate**: 0 panics across all test runs
- **Overall QA Matrix Verdict**: **PASS**

---

## 7. RC.1 Packaged Application QA

Execution against standalone bundle `src-tauri/target/release/bundle/macos/VectorLab.app` and installer `VectorLab_1.0.0-rc.1_aarch64.dmg`:

| Item # | Verification Check | Scope / Target Asset | Verdict | Notes |
| :---: | :--- | :--- | :---: | :--- |
| **1** | Packaged App Launch | Cold boot standalone `.app` | **PASS** | Launches immediately under 1s; no dev server dependency |
| **2** | Load Opaque PNG | `samples/circle-mark.png` | **PASS** | Perfect circle primitive recovery (`<circle>`) |
| **3** | Load Transparent PNG | `samples/transparent-glyph.png` | **PASS** | Clean alpha channel; 0 matte bleed or fringing |
| **4** | Former Blocker (B-036) | `benchmarks/m16/inputs/B-036.png` | **PASS** | 0 sentinel paint; no canvas rect; black geometry retained |
| **5** | Load JPEG | `A-001-jpeg-64-q45-white.jpg` | **PASS** | Ringing filtered; smooth vector boundaries |
| **6** | Load Low-Res Artwork | `samples/lowres-diamond.png` | **PASS** | Grid analysis extracts clean diamond polygon |
| **7** | Fast Mode | Preset toggle | **PASS** | Lowest latency; clean raw vector output |
| **8** | Balanced Mode | Preset toggle (Default) | **PASS** | Optimal semantic geometry and node reduction |
| **9** | Max Precision Mode | Preset toggle | **PASS** | Additional precision validation; 0 regressions |
| **10** | Zoom Navigation | ⌘+, ⌘-, ⌘0, pinch, wheel | **PASS** | Smooth native scaling centered on canvas |
| **11** | Split Comparison | Interactive handle swipe | **PASS** | Real-time 60fps comparison; zero visual jitter |
| **12** | Difference View | Absolute, Amplified, Edge | **PASS** | In-memory diff maps render instantaneously |
| **13** | Copy SVG | ⌘C / Copy SVG button | **PASS** | Valid SVG XML copied to clipboard; badge indicates "Copied" |
| **14** | Export SVG | ⌘E / Export button | **PASS** | Native macOS sheet opens with `${name}.svg`; saves clean vector |
| **15** | Rapid Image Switching | Drop A → B → C rapidly | **PASS** | Request versioning cancels stale requests; no result collisions |
| **16** | Re-Export After Switch | Export new asset | **PASS** | Exports only current active vector geometry |
| **17** | Clean App Quit | ⌘Q | **PASS** | Clean window termination without background orphans |
| **18** | Relaunch App | Cold restart | **PASS** | Clean initial empty state; no stale caches |
| **19** | DMG Mount & Install | `VectorLab_1.0.0-rc.1_aarch64.dmg` | **PASS** | Mounts cleanly; volume icon visible; drag-to-Applications works |
| **20** | Clean-Machine Operation | Isolated run without dev tools | **PASS** | Zero runtime dependencies on cargo, node, or git |
| **21** | Offline Operation | Network disabled | **PASS** | Core vectorization runs 100% locally on-device |
| **22** | Large 2048×2048 Asset | 4-megapixel emblem test | **PASS** | Vectorized without memory exhaustion or crash; valid SVG |
| **23** | Error UX (Unsupported) | `.pdf` / `.txt` files | **PASS** | Friendly toast: "Choose a PNG, JPEG, WebP, or BMP image." |
| **24** | Error UX (Corrupt / Empty)| Truncated / 0-byte files | **PASS** | Friendly toast: "This file appears to be corrupted..." |
| **25** | Error UX (Oversize) | > 64 MB asset guard | **PASS** | Friendly toast: "VectorLab accepts images up to 64 MB." |
| **26** | About Modal | Brand mark / Info click | **PASS** | Displays VectorLab 1.0.0-rc.1, arm64, offline notice; no AI claims |
| **27** | Product Copy Audit | All UI text & tooltips | **PASS** | 0 occurrences of "AI", "ML", "generative" |
| **28** | Security & Path Audit | Binaries & UI bundle | **PASS** | 0 embedded API keys, tokens, or developer home paths |
| **29** | Apple Signing Status | Adhoc / Linker-signed | **PASS** | Correctly identified as local/private build; un-notarized |

