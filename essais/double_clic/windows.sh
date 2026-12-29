#!/bin/bash
# From the Mac, build dist/OMFS Planner (essai).exe for 64-bit Windows. Needs Rust (target x86_64-pc-windows-gnu),
# mingw-w64 and cmake on PATH; the result is one file that needs nothing.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
export CMAKE_TOOLCHAIN_FILE="$here/mingw.cmake"
export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=x86_64-w64-mingw32-g++
# C++ and thread libraries inside the program rather than beside it.
# A folder holding only the static version, searched first: otherwise the linker prefers the DLL.
only="$here/../vue_3d/target/mingw-static"; mkdir -p "$only"
cp "$(x86_64-w64-mingw32-g++ -print-file-name=libstdc++.a)" "$only/"
# Encoded form: the project path contains spaces.
export CARGO_ENCODED_RUSTFLAGS="$(printf '%s\x1f' -C target-feature=+crt-static -C link-arg=-static -L)native=$only"
cargo build --release --target x86_64-pc-windows-gnu --manifest-path "$here/../vue_3d/Cargo.toml"
mkdir -p "$here/dist"
exe="$here/dist/OMFS Planner (essai).exe"
cp "${CARGO_TARGET_DIR:-$here/../vue_3d/target}/x86_64-pc-windows-gnu/release/vue_3d.exe" "$exe"
x86_64-w64-mingw32-strip "$exe"
du -h "$exe"
