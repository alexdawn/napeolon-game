# Godot front end (prototype)

A Godot 4.6 project (GDScript, GL Compatibility renderer) on top of the Rust crates. The
Rust side is `crates/godot`, a gdext library; GDScript only draws and handles input. Plan and
progress: `docs/godot-plan.md`.

## Build and run (Linux)

```sh
tools/godot_build.sh                 # cargo build -p strategy-godot, copies the .so to godot/bin/
GODOT=~/Downloads/Godot_v4.6.1-stable_linux.x86_64
$GODOT --path godot --import         # once per fresh checkout (registers the extension)
$GODOT --path godot                  # run the map browser
$GODOT --path godot -e               # or open the editor
tools/godot_check.sh                 # headless smoke test: every map in maps/
```

`tools/godot_build.sh --release` builds the optimised library instead. Both scripts honour
`CARGO_TARGET_DIR`. Rebuild the library after changing Rust; the editor hot-reloads it.

Command-line options for the map browser (after `--`):
`--map NAME` (part of the file name), `--maps DIR`, `--screenshot FILE.png`, `--screenshot-all DIR`.

```sh
$GODOT --path godot -- --map us-states --screenshot /tmp/us.png
```

## Controls

Wheel or pinch to zoom, drag (any button) to pan, `F` to fit. Hover for a territory's name,
region and neighbours; click to select (the id goes to the status bar and stdout).

## Layout

- `scripts/main.gd`: map picker, camera, input, tooltip, screenshots.
- `scripts/map_view.gd` (`MapView`): builds the map nodes from `MapData`: a `Polygon2D` per
  filled piece (holes already cut by Rust), `Line2D` outlines, coasts and region borders, labels.
- `scripts/link_layer.gd`: `_draw()` for edges, nodes (maps without shapes), sea zones and links.
- `tests/smoke.gd`: the headless test run by `tools/godot_check.sh`.
- `strategy.gdextension`: points at `bin/libstrategy_godot.so` (not committed).
