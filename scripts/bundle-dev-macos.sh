#!/usr/bin/env bash
# Builds dist/Memocho.app for this Mac only, to try it.
set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/.."
export MACOSX_DEPLOYMENT_TARGET=15.0
cargo build --release --locked
./scripts/make-macos-app.sh target/release/memocho
echo dist/Memocho.app
