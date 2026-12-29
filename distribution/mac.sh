#!/bin/bash
# Build "OMFS Planner.app" in dist/. Needs Rust and cmake on PATH; the result needs nothing.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
root="$here/.."
app="$root/dist/OMFS Planner.app"
export MACOSX_DEPLOYMENT_TARGET=13.0
cargo build --offline --release --manifest-path "$root/Cargo.toml" -p app
rm -rf "$app"; mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$here/Info.plist" "$app/Contents/"
cp "${CARGO_TARGET_DIR:-$root/target}/release/omfs-planner" "$app/Contents/MacOS/omfs-planner"
strip "$app/Contents/MacOS/omfs-planner"
icons="$root/dist/icone.iconset"; mkdir -p "$icons"
uv run --offline --no-project --python 3.13 --with numpy python "$here/icone.py" "$icons/icon_512x512@2x.png"
for s in 16 32 128 256 512; do sips -z $s $s "$icons/icon_512x512@2x.png" --out "$icons/icon_${s}x$s.png" >/dev/null; done
iconutil -c icns "$icons" -o "$app/Contents/Resources/icone.icns"
rm -rf "$icons"
codesign --force --sign - "$app"   # local signature only: another Mac will ask before opening it
du -sh "$app"
