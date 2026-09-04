# Contributing to VectorLab

Thank you for your interest in contributing to VectorLab!

---

## Development Setup

### Prerequisites

- macOS 13 Ventura or newer (Apple Silicon arm64)
- Command line developer tools (`xcode-select --install`)
- Node.js 20+ and npm 10+
- Stable Rust toolchain (`rustup default stable`, target `aarch64-apple-darwin`)

### Setting Up the Environment

1. Fork and clone the repository:
   ```bash
   git clone https://github.com/YOUR_USERNAME/vectorlab.git
   cd vectorlab
   ```
2. Install npm dependencies:
   ```bash
   npm install
   ```
3. Run the development environment:
   ```bash
   npm run tauri dev
   ```

---

## Running Tests & Checks

Before submitting a pull request, verify all test suites pass cleanly:

### 1. Frontend Tests & Build

```bash
# Run Vitest unit tests
npm test

# Verify frontend TypeScript build
npm run build
```

### 2. Rust Backend Tests & Formatting

```bash
# Run unit and integration tests
cargo test --manifest-path src-tauri/Cargo.toml

# Check Rust code formatting
cargo fmt --check --manifest-path src-tauri/Cargo.toml

# Check all compilation targets
cargo check --all-targets --manifest-path src-tauri/Cargo.toml
```

---

## Guidelines for Contributions

### Reconstruction Pipeline Integrity

Changes to reconstruction behavior should include regression coverage:
- Any modification to contour tracing, primitive fitting, curve simplification, stroke inference, or alpha handling must demonstrate zero regressions across existing test fixtures.
- Generated SVG outputs must never contain embedded raster `<image>` tags or data URLs.
- Always include automated tests for newly added edge cases or bug fixes.

### Formatting & Style

- Rust code should follow standard formatting (`cargo fmt`).
- Frontend code should use standard TypeScript / React conventions without lint warnings.
- Keep commit messages descriptive and concise.

### Pull Requests & Issues

- Describe the problem being solved and the proposed solution.
- For bug reports, include the input image dimensions, format, reproduction steps, and expected output. Please do not share sensitive or proprietary images.

---

## Contribution Licensing

By submitting a contribution to VectorLab, you agree that your contribution may be distributed under VectorLab's project license: Apache License 2.0 subject to Commons Clause License Condition v1.0.
