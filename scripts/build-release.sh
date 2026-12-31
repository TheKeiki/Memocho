#!/usr/bin/env bash
# Builds the program for the packages: target/[TARGET/]dist/memocho.
# Any arguments go to cargo, such as `--target x86_64-apple-darwin`.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"
# Without this, the program carries the folders of whoever builds it.
cargo_home="${CARGO_HOME:-$HOME/.cargo}"
export RUSTFLAGS="--remap-path-prefix=$HOME=/home --remap-path-prefix=$cargo_home=/cargo --remap-path-prefix=$root=/memocho"
cargo build --locked --profile dist -p memocho "$@"
