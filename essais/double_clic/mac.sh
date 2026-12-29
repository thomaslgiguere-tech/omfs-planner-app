#!/bin/bash
# Build "OMFS Planner (essai).app" in dist/. Needs Rust and cmake on PATH; the result needs nothing.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
app="$here/dist/OMFS Planner (essai).app"
export MACOSX_DEPLOYMENT_TARGET=13.0
cargo build --release --manifest-path "$here/../vue_3d/Cargo.toml"
rm -rf "$app"; mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$here/Info.plist" "$app/Contents/"
cp "${CARGO_TARGET_DIR:-$here/../vue_3d/target}/release/vue_3d" "$app/Contents/MacOS/omfs-planner"
strip "$app/Contents/MacOS/omfs-planner"
set_="$here/dist/icone.iconset"; mkdir -p "$set_"
uv run --offline --no-project --python 3.13 --with numpy python "$here/icone.py" "$set_/icon_512x512@2x.png"
for s in 16 32 128 256 512; do sips -z $s $s "$set_/icon_512x512@2x.png" --out "$set_/icon_${s}x$s.png" >/dev/null; done
iconutil -c icns "$set_" -o "$app/Contents/Resources/icone.icns"
rm -rf "$set_"
codesign --force --sign - "$app"   # local signature only: another Mac will ask before opening it
du -sh "$app"
