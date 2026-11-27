#!/usr/bin/env bash
# Headless smoke test of the Godot project: builds the Rust library, imports the project and
# runs godot/tests/smoke.gd, which loads and draws every map in maps/ and checks node counts.
#   tools/godot_check.sh            (GODOT=/path/to/godot to override the binary)
#   tools/godot_check.sh --no-build (skip cargo)
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
godot="${GODOT:-$(command -v godot || echo "$HOME/Downloads/Godot_v4.6.1-stable_linux.x86_64")}"
[[ "${1:-}" == "--no-build" ]] || "$root/tools/godot_build.sh"
# First run (or a fresh clone): import so .godot/extension_list.cfg registers the extension.
"$godot" --headless --path "$root/godot" --import >/dev/null 2>&1 || true
# A GDScript error aborts the test function without quitting, hence the timeout.
timeout 300 "$godot" --headless --path "$root/godot" -s res://tests/smoke.gd
