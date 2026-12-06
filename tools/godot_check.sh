#!/usr/bin/env bash
# Headless checks of the Godot project (Napoleonic Europe 1805): builds the Rust library,
# imports the project and runs
#  - godot/tests/smoke.gd: the main menu over the Europe map, the quick-start request, and every
#    map in maps/ through MapView with node counts (the replay viewer opens any log);
#  - godot/tests/replay_check.gd: ReplayLog and the replay scene against the engine's own
#    re-simulation of fresh game logs of every ruleset, written with reference states by the
#    replay_fixtures binary into a temporary directory (owners, armies, unit types, marshals),
#    plus every sample log in viewer/samples, scenario fields (VP, labels), paced playback, the
#    retry stub, the recent-logs list and input while a scene has no camera;
#  - godot/tests/play_check.gd: the Europe new-game screen (lengths, nations with difficulty and
#    blurb, hot seat), scripted humans in Europe games through the play scene (battles, joins,
#    naval landings, diplomacy, hot seat with the cover, saves, surrender, retry, playtest 3,
#    the round-4 UI), abandon; logs go to a temp dir.
#   tools/godot_check.sh            (GODOT=/path/to/godot to override the binary)
#   tools/godot_check.sh --no-build (skip cargo for the library; fixtures are still generated)
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
godot="${GODOT:-$(command -v godot || echo "$HOME/Downloads/Godot_v4.6.1-stable_linux.x86_64")}"
cargo="${CARGO:-$(command -v cargo || echo "$HOME/.cargo/bin/cargo")}"
[[ "${1:-}" == "--no-build" ]] || "$root/tools/godot_build.sh"
# First run (or a fresh clone): import so .godot/extension_list.cfg registers the extension.
"$godot" --headless --path "$root/godot" --import >/dev/null 2>&1 || true

fixtures="$(mktemp -d "${TMPDIR:-/tmp}/godot-replay-XXXXXX")"
trap 'rm -rf "$fixtures"' EXIT
(cd "$root" && "$cargo" run -q -p strategy-godot --bin replay_fixtures -- "$fixtures" "$root")

# A GDScript error aborts the test function without quitting, hence the timeouts.
status=0
timeout 300 "$godot" --headless --path "$root/godot" -s res://tests/smoke.gd || status=1
REPLAY_FIXTURES="$fixtures" timeout 300 "$godot" --headless --path "$root/godot" -s res://tests/replay_check.gd || status=1
mkdir -p "$fixtures/runs"
REPLAY_FIXTURES="$fixtures" PLAY_RUNS="$fixtures/runs" timeout 1500 "$godot" --headless --path "$root/godot" -s res://tests/play_check.gd || status=1
exit $status
