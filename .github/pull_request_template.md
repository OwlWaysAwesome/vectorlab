## Description

Briefly describe the changes made in this pull request and the rationale behind them.

## Related Issues

Fixes #

## Pull Request Checklist

Please ensure each of the following before requesting a review:

- [ ] `npm test` passes (frontend unit tests).
- [ ] `npm run build` succeeds (frontend TypeScript / Vite build).
- [ ] `cargo fmt --check --manifest-path src-tauri/Cargo.toml` passes.
- [ ] `cargo check --all-targets --manifest-path src-tauri/Cargo.toml` passes.
- [ ] `cargo test --manifest-path src-tauri/Cargo.toml` passes (143+ Rust tests).
- [ ] If reconstruction behavior was modified, regression coverage is included and no existing benchmark cases regress.
- [ ] Generated SVG output is verified to contain zero embedded raster `<image>` tags.
- [ ] No temporary files, debug logging (`console.log`, `dbg!`), or build outputs are included.
