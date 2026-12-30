#!/bin/bash
# From the Mac, build dist/windows/OMFS Planner.exe for 64-bit Windows: one file that needs nothing. Needs Rust (target
# x86_64-pc-windows-gnu), mingw-w64 and cmake on PATH. "windows.sh tests" builds the test programs too, in dist/windows/tests.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
root="$here/.."
target="${CARGO_TARGET_DIR:-$root/target}"
t=x86_64-pc-windows-gnu; mingw=x86_64-w64-mingw32
out="$root/dist/windows"; work="$target/mingw"; mkdir -p "$out" "$work/static"
export CMAKE_TOOLCHAIN_FILE="$here/mingw.cmake"
export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=$mingw-g++
# C++ and thread libraries inside the program rather than beside it.
# A folder holding only the static version, searched first: otherwise the linker prefers the DLL.
cp "$($mingw-g++ -print-file-name=libstdc++.a)" "$work/static/"
# The icon and the version Windows shows for the file.
version="$(sed -n 's/^version = "\(.*\)"/\1/p' "$root/Cargo.toml" | head -1)"
uv run --offline --no-project --python 3.13 --with numpy python "$here/icone.py" "$work/icone.png"
for s in 16 32 48 256; do sips -z $s $s "$work/icone.png" --out "$work/$s.png" >/dev/null; done
uv run --offline --no-project --python 3.13 python "$here/ressource.py" "$work" "$version" > "$work/app.rc"
(cd "$work" && $mingw-windres app.rc -O coff -o app.res.o)
# Encoded form: the project path contains spaces. The folders of this Mac, with the name of its owner, stay out of the program.
export CARGO_ENCODED_RUSTFLAGS="$(printf '%s\x1f' -C target-feature=+crt-static -C link-arg=-static "--remap-path-prefix=$HOME=~" -L)native=$work/static"$'\x1f-Clink-arg='"$work/app.res.o"
cargo build --offline --release --target $t --manifest-path "$root/Cargo.toml" -p app
if [ "${1:-}" = tests ]; then
    rm -rf "$out/tests"; mkdir -p "$out/tests"
    cargo test --offline --release --no-run --target $t --manifest-path "$root/Cargo.toml" --workspace 2>&1 | sed -n 's/.*(\(.*\.exe\))/\1/p' | while read -r f; do
        $mingw-strip -o "$out/tests/$(basename "$f" | sed 's/-[0-9a-f]*\.exe$/.exe/')" "$([ -f "$f" ] && echo "$f" || echo "$root/$f")"
    done
    ls -la "$out/tests"; exit
fi
exe="$out/OMFS Planner.exe"
cp "$target/$t/release/omfs-planner.exe" "$exe"
$mingw-strip "$exe"
cp "$root/LICENSE" "$out/LICENSE.txt"
uv run --offline --no-project --python 3.13 python "$here/licences.py" $t > "$out/LICENCES-TIERCES.txt"
rm -f "$root/dist/OMFS-Planner-Windows.zip"
(cd "$out" && zip -q -9 ../OMFS-Planner-Windows.zip "OMFS Planner.exe" LICENSE.txt LICENCES-TIERCES.txt)
du -h "$exe" "$root/dist/OMFS-Planner-Windows.zip"
