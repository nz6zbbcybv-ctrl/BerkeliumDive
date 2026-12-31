#!/bin/sh
# Draws every state of the Mac window into a folder (default: dist/snapshots).
set -eu
cd "$(dirname "$0")/.."
out=${1:-dist/snapshots}
mkdir -p "$out"
swiftc -O -D SNAPSHOT -parse-as-library -target arm64-apple-macos13.0 app/mac/Sources/*.swift app/mac/dev/Snapshot.swift -o "$out/draw"
"$out/draw" "$out"
rm "$out/draw"
