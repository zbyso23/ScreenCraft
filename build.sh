#!/bin/sh
set -eu
cd "$(dirname "$0")"
# Use an explicitly supplied stable toolchain, or cargo already on PATH.
if [ -n "${RUST_TOOLCHAIN_DIR:-}" ]; then PATH="$RUST_TOOLCHAIN_DIR/bin:$PATH"; export PATH; fi
export CARGO_NET_OFFLINE=true
cargo build --release --locked --offline --target-dir target
