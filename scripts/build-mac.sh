#!/bin/sh
# Builds dist/Berkelium Dive.app, or $OUT/Berkelium Dive.app. Set SIGN_AS to a Developer ID to sign for release.
# Without it the app is signed for this Mac only, and macOS will ask for its
# permissions again after each rebuild.
set -eu
cd "$(dirname "$0")/.."
cargo build --release
out=${OUT:-dist}
app="$out/Berkelium Dive.app/Contents"
rm -rf "$out/Berkelium Dive.app"
mkdir -p "$app/MacOS" "$app/Resources"
swiftc -O -whole-module-optimization -parse-as-library -target "$(uname -m)-apple-macos13.0" app/mac/Sources/*.swift -o "$app/MacOS/berkelium-app"
strip -x "$app/MacOS/berkelium-app"
swiftc -O -target "$(uname -m)-apple-macos14.0" app/mac/eyes/main.swift -o "$app/MacOS/berkelium-eyes"
swiftc -O -target "$(uname -m)-apple-macos13.0" app/mac/voice/main.swift -o "$app/MacOS/berkelium-voice"
swiftc -O -target "$(uname -m)-apple-macos13.0" app/mac/cloud/main.swift -o "$app/MacOS/berkelium-cloud"
swiftc -O -target "$(uname -m)-apple-macos13.0" app/mac/tools/main.swift -o "$app/MacOS/berkelium-tools"
cp target/release/berkelium target/release/berkelium-brain "$app/MacOS/"
cp app/mac/Resources/Info.plist "$app/"
cp app/mac/voice/kokoro.py "$app/Resources/"
cp app/mac/Resources/icon.icns LICENSE NOTICES.md "$app/Resources/"
for helper in berkelium-brain berkelium-eyes berkelium-voice berkelium-cloud berkelium-tools berkelium; do
  codesign --force --options runtime --sign "${SIGN_AS:--}" "$app/MacOS/$helper"
done
codesign --force --options runtime --entitlements app/mac/mac.entitlements --sign "${SIGN_AS:--}" "$out/Berkelium Dive.app"
codesign --verify --strict "$out/Berkelium Dive.app"
du -sh "$out/Berkelium Dive.app"
