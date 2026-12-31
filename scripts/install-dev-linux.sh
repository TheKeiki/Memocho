#!/usr/bin/env bash
# Adds this checkout's release build to the current user's applications.
# `--remove` undoes it. It does not change which application opens text files.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
id=io.github.TheKeiki.Memocho
data="${XDG_DATA_HOME:-$HOME/.local/share}"
desktop="$data/applications/$id.desktop"
theme="$data/icons/hicolor"
icon="$theme/scalable/apps/$id.svg"

if [[ "${1:-}" == "--remove" ]]; then
    rm -f "$desktop" "$icon"
else
    (cd "$root" && cargo build --release --locked)
    install -Dm644 "$root/assets/icon/memocho.svg" "$icon"
    mkdir -p "${desktop%/*}"
    sed "s|^Exec=memocho|Exec=\"$root/target/release/memocho\"|" \
        "$root/packaging/$id.desktop" > "$desktop"
fi
update-desktop-database "$data/applications"
# With a cache present, GTK and GNOME ignore icons that are not listed in it.
if [[ -f "$theme/icon-theme.cache" ]]; then
    gtk4-update-icon-cache --force --ignore-theme-index "$theme"
fi
