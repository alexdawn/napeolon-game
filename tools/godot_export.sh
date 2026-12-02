#!/usr/bin/env bash
# Linux export of the Godot front end (M7): builds the optimised Rust library, exports the
# project with the installed 4.6.1 templates (pck embedded), and lays out a self-contained
# directory next to the executable:
#   build/linux/strategy-game.x86_64        the game (Godot runtime + project)
#   build/linux/libstrategy_godot.so        the Rust engine, agents and sessions (gdext)
#   build/linux/maps/ docs/ viewer/samples/ data the Rust side reads from disk
#   build/linux/runs/human/                 where played games are logged
# then runs the exported binary's self-test (`-- --smoke`) headless and packs
# build/strategy-game-linux-x86_64.tar.gz.
#   tools/godot_export.sh            (GODOT=/path/to/godot to override the binary)
#   tools/godot_export.sh --no-test  (skip the self-test)
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
godot="${GODOT:-$(command -v godot || echo "$HOME/Downloads/Godot_v4.6.1-stable_linux.x86_64")}"
out="$root/build/linux"
"$root/tools/godot_build.sh" --release
rm -rf "$out"
mkdir -p "$out"
"$godot" --headless --path "$root/godot" --import >/dev/null 2>&1 || true
"$godot" --headless --path "$root/godot" --export-release "Linux" "$out/strategy-game.x86_64"
# Godot copies the GDExtension library next to the executable; make sure it is the release one.
cp "$root/godot/bin/libstrategy_godot.so" "$out/libstrategy_godot.so"
# The release profile keeps debug info (about 100 MB); the shipped library doesn't need it.
strip --strip-debug "$out/libstrategy_godot.so" 2>/dev/null || true
mkdir -p "$out/maps" "$out/docs" "$out/viewer/samples" "$out/runs/human"
cp "$root"/maps/*.json "$out/maps/"
cp "$root"/docs/rules-play.md "$root"/docs/rules-napoleonic.md "$root"/docs/rules-naval.md "$out/docs/"
cp "$root"/viewer/samples/*.jsonl "$out/viewer/samples/"
cat > "$out/README.txt" <<'TXT'
Strategy Game (Godot front end), Linux x86_64 build.

Run ./strategy-game.x86_64 (maps browser; "New game" to play, "Replays" for logs).
Quick game:   ./strategy-game.x86_64 -- --play maps/twin-seas.json --ai greedy,mcts:time_ms=500
Europe 1805:  ./strategy-game.x86_64 -- --play maps/europe-naval.json --ai greedy,greedy,greedy,greedy,greedy,greedy --rules '{"preset":"napoleonic-europe"}'
Replay a log: ./strategy-game.x86_64 -- --log runs/human/<file>.jsonl
Self-test:    ./strategy-game.x86_64 --headless -- --smoke
Played games are logged to runs/human/ next to the executable.
TXT
if [[ "${1:-}" != "--no-test" ]]; then
  (cd "$out" && timeout 300 ./strategy-game.x86_64 --headless -- --smoke)
fi
tar -czf "$root/build/strategy-game-linux-x86_64.tar.gz" -C "$root/build" linux
echo "exported to $out and build/strategy-game-linux-x86_64.tar.gz"
