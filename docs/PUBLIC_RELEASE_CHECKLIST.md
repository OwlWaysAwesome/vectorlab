# VectorLab 1.0.0 — Public Release Checklist

This checklist verifies all legal, architectural, privacy, security, and build requirements for public GitHub repository preparation.

---

## Legal & Licensing Model

- [x] **Apache License 2.0 included**: Full official text provided in `LICENSE` and `LICENSE-APACHE-2.0`.
- [x] **Commons Clause v1.0 included**: Full official text provided in `LICENSE` and `COMMONS-CLAUSE.md`.
- [x] **VectorLab identified as source-available**: Classified strictly as *source-available*; not misrepresented as OSI open-source or non-commercial.
- [x] **Business/commercial use clearly allowed**: Commercial and internal company use is explicitly permitted and welcomed.
- [x] **Sale of VectorLab itself restricted under Commons Clause**: Prohibits selling VectorLab itself or offering a paid hosted product/service substantially deriving its value from VectorLab.
- [x] **Third-party notices present**: `THIRD_PARTY_NOTICES.md` documents all direct runtime dependencies (Rust and frontend) with exact licenses and MPL-2.0 notice for `resvg`, as well as open benchmark dataset assets.
- [x] **Package metadata updated**:
  - `package.json`: `"license": "SEE LICENSE IN LICENSE"`
  - `src-tauri/Cargo.toml`: `license-file = "../LICENSE"`

---

## Privacy, Security & Hygiene

- [x] **Secret scan passed**: Scanned for `API_KEY`, `SECRET`, `TOKEN`, `PASSWORD`, `PRIVATE KEY`, `sk-`, `Bearer`, `Authorization`. Zero secrets found.
- [x] **Personal path scan passed**: Scanned for absolute home directory patterns. All absolute user paths eliminated in favor of relative paths.
- [x] **Build artifacts ignored**: `dist/`, `target/`, `node_modules/`, `*.app`, `*.dmg`, `.DS_Store`, `*.log`, and temporary directories excluded by `.gitignore`.
- [x] **No binaries committed**: No Mach-O executables, `.dmg`, `.app`, or large compiled binaries staged for git tracking.
- [x] **No temporary debug spam**: Verified zero `console.log` in frontend and zero `dbg!` in Rust backend.

---

## Documentation & Repository Metadata

- [x] **README verified**:
  - Accurate product description (deterministic CV / computational geometry; zero AI marketing hype).
  - Explicit platform requirements: Apple Silicon Mac, macOS 13 Ventura or newer.
  - Complete features list, input/output formats, and V1 scope limitations.
  - Accurate license wording and commercial use permissions.
  - Verified local setup and build instructions.
  - Factual internal evaluation metrics (510/510 valid SVGs, 0 regressions).
- [x] **Architecture documentation**: `docs/ARCHITECTURE.md` details the complete multi-stage pipeline.
- [x] **Benchmark documentation**: `docs/BENCHMARKS.md` documents evaluation corpus methodology and metrics.
- [x] **Contributing guide**: `CONTRIBUTING.md` includes contribution guidelines and Apache 2.0 + Commons Clause contribution agreement (no CLA).
- [x] **Security policy**: `SECURITY.md` provides private disclosure guidance via GitHub Security Advisories.
- [x] **Issue & PR templates**:
  - `.github/ISSUE_TEMPLATE/bug_report.yml`
  - `.github/ISSUE_TEMPLATE/feature_request.yml`
  - `.github/pull_request_template.md`
- [x] **CI workflow**: `.github/workflows/ci.yml` configured for `macos-14` runner.

---

## Verification & Build Validation

- [x] **Fresh clone npm install / npm ci**: PASS
- [x] **Frontend unit tests (Vitest)**: PASS (10/10 tests pass)
- [x] **Frontend production build (Vite)**: PASS (`npm run build`)
- [x] **Rust formatting (`cargo fmt`)**: PASS
- [x] **Rust compilation targets (`cargo check`)**: PASS
- [x] **Rust unit and integration tests**: PASS (143/143 tests pass)
- [x] **Native production build (`npx tauri build`)**: PASS (generates native arm64 `.app` and `.dmg`)
- [x] **No remote push performed**: Repository prepared locally; zero remote operations executed.

---

## Status Verdict

```text
STATUS: ALL CHECKS PASSED
VECTORLAB PUBLIC REPOSITORY: READY FOR GITHUB
```
