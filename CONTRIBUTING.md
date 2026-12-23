# Contributing to VectorLab

Thank you for your interest in contributing to VectorLab!

---

## Development Setup

### Prerequisites
- **Node.js** 20+ (22 recommended) and **npm** 10+
- **Rust** stable toolchain (`rustup default stable`, Rust 1.77.2+)
- **WebAssembly target** (optional for desktop-only work, required for browser/Figma checks):
  ```bash
  rustup target add wasm32-unknown-unknown
  ```
- **Platform native dependencies**:
  - **macOS**: Xcode Command Line Tools (`xcode-select --install`)
  - **Linux (Ubuntu/Debian)**:
    ```bash
    sudo apt-get install -y libwebkit2gtk-4.1-dev libgtk-3-dev libssl-dev \
      libayatana-appindicator3-dev librsvg2-dev libxdo-dev pkg-config
    ```
  - **Windows**: Microsoft C++ Build Tools and WebView2

### Setting Up the Environment

1. Fork and clone the repository:
   ```bash
   git clone https://github.com/YOUR_USERNAME/vectorlab.git
   cd vectorlab
   ```
2. Install npm dependencies:
   ```bash
   npm ci
   ```
3. Run the desktop app in development mode:
   ```bash
   npm run tauri dev
   ```
   Or run the browser WebAssembly demo locally:
   ```bash
   npm run build:wasm && npm run dev
   ```

---

## Running Tests & Checks

Before submitting a pull request, verify all checks match CI (`.github/workflows/ci.yml`):

### 1. Frontend Security, Tests & Build
```bash
npm audit --audit-level=high
npm test
npm run build
```

### 2. Rust Core, CLI & Benchmark Checks
```bash
cargo fmt --check --manifest-path src-tauri/Cargo.toml
cargo fmt --check --manifest-path crates/vectorlab-wasm/Cargo.toml
cargo check --all-targets --manifest-path src-tauri/Cargo.toml
cargo check --manifest-path benchmarks/m16/evaluation/Cargo.toml
cargo test --manifest-path src-tauri/Cargo.toml
```

### 3. WebAssembly Core & Bindings
```bash
cargo check --manifest-path src-tauri/Cargo.toml --no-default-features --lib --target wasm32-unknown-unknown
cargo check --manifest-path crates/vectorlab-wasm/Cargo.toml --target wasm32-unknown-unknown
cargo test --manifest-path crates/vectorlab-wasm/Cargo.toml
```

---

## Guidelines for Contributions

### Reconstruction Pipeline Integrity
Changes to reconstruction behavior should include regression coverage:
- Any modification to contour tracing, primitive fitting, curve simplification, gradient recovery, stroke inference, or alpha handling must demonstrate zero regressions across existing test fixtures.
- Generated SVG outputs must never contain embedded raster `<image>` tags, `<script>`/`<foreignObject>` tags, event handlers, or unsafe data URLs.
- Keep the core library (`src-tauri`, `--no-default-features`) free of desktop-only dependencies so `wasm32-unknown-unknown` builds stay green.
- Always include automated tests for newly added edge cases or bug fixes.

### Formatting & Style
- Format Rust code with `cargo fmt`.
- Keep TypeScript / React strict (`tsc -b`) with zero build errors.
- Keep commit messages descriptive and concise.

### Pull Requests & Issues
- Describe the problem being solved and the proposed solution.
- For bug reports, include input image dimensions, format, reproduction steps, and expected output. Please do not share sensitive or proprietary images.

---

## Contribution Licensing

By submitting a contribution to VectorLab, you agree that your contribution may be distributed under VectorLab's project license: Apache License 2.0 subject to Commons Clause License Condition v1.0.
