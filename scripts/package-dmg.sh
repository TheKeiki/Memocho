#!/usr/bin/env bash
# Builds dist/Memocho-VERSION.dmg, for Apple Silicon and Intel. Needs Xcode and
# `rustup target add aarch64-apple-darwin x86_64-apple-darwin`.
set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/.."
export MACOSX_DEPLOYMENT_TARGET=15.0
version="$(cargo pkgid -p memocho | sed "s/.*[#@]//")"
work=target/dmg
dmg="dist/Memocho-$version.dmg"
targets=(aarch64-apple-darwin x86_64-apple-darwin)

rm -rf "$work"
mkdir -p "$work/disk" dist
programs=()
for target in "${targets[@]}"; do
    ./scripts/build-release.sh --target "$target"
    programs+=("target/$target/dist/memocho")
done
lipo -create -output "$work/memocho" "${programs[@]}"
if grep -qF "$HOME" "$work/memocho"; then
    echo "The program mentions $HOME" >&2
    exit 1
fi
./scripts/third-party-licenses.py "${targets[@]}" "$work/THIRD-PARTY-LICENSES.txt"
./scripts/make-macos-app.sh "$work/memocho" "$work/THIRD-PARTY-LICENSES.txt"
codesign --verify --strict --verbose=2 dist/Memocho.app
lipo -info dist/Memocho.app/Contents/MacOS/memocho

ditto dist/Memocho.app "$work/disk/Memocho.app"
ln -s /Applications "$work/disk/Applications"
hdiutil create -quiet -ov -volname Memocho -fs HFS+ -format UDZO -srcfolder "$work/disk" "$dmg"
hdiutil verify -quiet "$dmg"
ls -l "$dmg"
