#!/usr/bin/env bash
# Makes dist/Memocho.app, signed ad hoc, around a program already built.
# make-macos-app.sh PROGRAM [FILE...]   The files go to its resources.
set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/.."
program="$1"
shift
version="$(cargo pkgid -p memocho | sed "s/.*[#@]//")"
app=dist/Memocho.app
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$program" "$app/Contents/MacOS/memocho"
cp assets/icon/memocho.icns LICENSE NOTICE "$@" "$app/Contents/Resources/"
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleIdentifier</key><string>io.github.TheKeiki.Memocho</string>
    <key>CFBundleName</key><string>Memocho</string>
    <key>CFBundleExecutable</key><string>memocho</string>
    <key>CFBundleIconFile</key><string>memocho</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>$version</string>
    <key>CFBundleVersion</key><string>1</string>
    <key>CFBundleDevelopmentRegion</key><string>en</string>
    <key>CFBundleLocalizations</key><array><string>en</string><string>es</string></array>
    <key>LSMinimumSystemVersion</key><string>15.0</string>
    <key>NSHighResolutionCapable</key><true/>
    <key>CFBundleDocumentTypes</key>
    <array>
        <dict>
            <key>CFBundleTypeName</key><string>Text</string>
            <key>CFBundleTypeRole</key><string>Editor</string>
            <key>LSHandlerRank</key><string>Alternate</string>
            <key>LSItemContentTypes</key>
            <array><string>public.plain-text</string></array>
        </dict>
    </array>
</dict>
</plist>
PLIST
codesign --force --sign - "$app"
touch "$app" # Makes Finder read the icon again.
