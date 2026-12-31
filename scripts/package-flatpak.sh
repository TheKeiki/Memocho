#!/usr/bin/env bash
# Builds dist/memocho-VERSION.flatpak. Needs flatpak-builder and, from Flathub,
# org.freedesktop.Sdk and its rust-stable extension, both 26.08.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"
id=io.github.TheKeiki.Memocho
version="$(cargo pkgid -p memocho | sed 's/.*[#@]//')"
work="$root/target/flatpak"

mkdir -p "$work" dist
flatpak-builder --force-clean --default-branch=stable --state-dir="$work/state" \
    --repo="$work/repo" "$work/build" "packaging/$id.yml"
flatpak build-bundle "$work/repo" "dist/memocho-$version.flatpak" "$id" stable \
    --runtime-repo=https://dl.flathub.org/repo/flathub.flatpakrepo
ls -l "dist/memocho-$version.flatpak"
