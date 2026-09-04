#!/bin/sh
set -eu

SCRIPT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
WORKSPACE_DIR=$(CDPATH= cd -- "$SCRIPT_DIR/../.." && pwd)

cd "$WORKSPACE_DIR"
cargo run --release --offline --manifest-path benchmarks/m16/evaluation/Cargo.toml
python3 benchmarks/m16/evaluation/analyze.py

