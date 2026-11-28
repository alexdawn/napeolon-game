#!/usr/bin/env bash
# Build the gdext library (crates/godot) and copy it to godot/bin/, where
# godot/strategy.gdextension expects it.
#   tools/godot_build.sh            debug build
#   tools/godot_build.sh --release  release build
# Honours CARGO_TARGET_DIR (default: target). Linux only for now.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
cargo="${CARGO:-$(command -v cargo || echo "$HOME/.cargo/bin/cargo")}"
profile=debug
args=()
if [[ "${1:-}" == "--release" ]]; then profile=release; args+=(--release); fi
target="${CARGO_TARGET_DIR:-target}"
[[ "$target" = /* ]] || target="$root/$target"
(cd "$root" && CARGO_TARGET_DIR="$target" "$cargo" build -p strategy-godot "${args[@]}")
mkdir -p "$root/godot/bin"
cp "$target/$profile/libstrategy_godot.so" "$root/godot/bin/libstrategy_godot.so"
echo "copied $profile library to godot/bin/libstrategy_godot.so"
