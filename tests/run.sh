#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
if [ -n "${RUST_TOOLCHAIN_DIR:-}" ]; then PATH="$RUST_TOOLCHAIN_DIR/bin:$PATH"; export PATH; fi
export CARGO_NET_OFFLINE=true
cargo fmt --all -- --check
cargo clippy --all-targets --locked --offline -- -D warnings
cargo test --locked --offline
cargo test --release --locked --offline
./build.sh
python3 tests/integration.py target/release/screencraft
python3 tests/interactive_test.py target/release
python3 tests/wayland_test.py target/release
python3 tests/install_test.py

# ScreenCraft 0.4.0 resident shortcut acceptance tests
python3 tests/shortcuts_test.py target/release/screencraft
python3 tests/resident_extra.py target/release/screencraft
python3 tests/service_test.py
