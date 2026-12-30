#!/bin/bash
# Build "OMFS Planner.app" in dist/. Needs Rust and cmake on PATH; the result needs nothing.
# It takes the place of the former one only once whole: an open window then offers « Actualiser ».
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
root="$here/.."
place="$root/dist/OMFS Planner.app"
new="$root/dist/.nouveau"; app="$new/OMFS Planner.app"
export MACOSX_DEPLOYMENT_TARGET=13.0
# The folders of this Mac, with the name of its owner, stay out of the program. Its own target: the everyday build keeps its cache.
t=aarch64-apple-darwin
CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=$HOME=~" cargo build --offline --release --target $t --manifest-path "$root/Cargo.toml" -p app
rm -rf "$new"; mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$here/Info.plist" "$app/Contents/"
cp "${CARGO_TARGET_DIR:-$root/target}/$t/release/omfs-planner" "$app/Contents/MacOS/omfs-planner"
strip "$app/Contents/MacOS/omfs-planner"
cp "$root/LICENSE" "$app/Contents/Resources/"
uv run --offline --no-project --python 3.13 python "$here/licences.py" > "$app/Contents/Resources/LICENCES-TIERCES.txt"
icons="$new/icone.iconset"; mkdir -p "$icons"
uv run --offline --no-project --python 3.13 --with numpy python "$here/icone.py" "$icons/icon_512x512@2x.png"
for s in 16 32 128 256 512; do sips -z $s $s "$icons/icon_512x512@2x.png" --out "$icons/icon_${s}x$s.png" >/dev/null; done
iconutil -c icns "$icons" -o "$app/Contents/Resources/icone.icns"
rm -rf "$icons"
codesign --force --sign - "$app"   # local signature only: another Mac will ask before opening it
if [ -e "$place" ]; then mv "$place" "$new/ancienne.app"; fi
mv "$app" "$place"
rm -rf "$new"
du -sh "$place"
