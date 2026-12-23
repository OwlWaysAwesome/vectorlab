# VectorLab for Figma (Offline WebAssembly Plugin)

Convert selected Figma raster layers or dropped PNG/JPEG/WebP/BMP images into clean, editable Figma vector nodes—100% locally via WebAssembly (`networkAccess.allowedDomains: ["none"]`).

## Build & Load in Figma Desktop

1. Install [`wasm-pack`](https://rustwasm.github.io/wasm-pack/installer/) and add the `wasm32-unknown-unknown` target:
   ```bash
   rustup target add wasm32-unknown-unknown
   cargo install wasm-pack
   ```
2. Build the WebAssembly module into `plugins/figma/wasm/`:
   ```bash
   npm run build:wasm:figma
   ```
3. In **Figma Desktop**, go to **Plugins → Development → Import plugin from manifest…** and select [`plugins/figma/manifest.json`](./manifest.json).

## Usage

- Select any raster layer/frame in Figma and click **Vectorize Selected Layer**, or drop an image directly into the plugin panel.
- Choose **Fast**, **Balanced**, or **Max Precision**, inspect the preview and fidelity stats, and click **Insert Vector into Figma**.
