#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."

# Nightly is used for formatting only, because .rustfmt.toml has unstable options.
FMT_TOOLCHAIN=nightly-2026-12-01
FMT_TOOLCHAIN=nightly

cargo "+$FMT_TOOLCHAIN" fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --locked
