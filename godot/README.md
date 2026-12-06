# Godot front end: Napoleonic Europe 1805

A Godot 4.6 project (GDScript, GL Compatibility renderer) on top of the Rust crates. It plays
one game, Napoleonic Europe 1805 (the `napoleonic-europe` presets on `maps/europe-naval.json`),
and replays game logs. The Rust side is `crates/godot`, a gdext library; GDScript only draws and
handles input. The engine, the AIs, the arena and the web viewer stay generic (the classic and
naval rules and the other maps are still there for the AI lab; the git tag `generic-engine-v1`
marks the Godot client before it became Europe-only). Plan and progress: `docs/godot-plan.md`.

## Build and run (Linux)

```sh
tools/godot_build.sh                 # cargo build -p strategy-godot, copies the .so to godot/bin/
GODOT=~/Downloads/Godot_v4.6.1-stable_linux.x86_64
$GODOT --path godot --import         # once per fresh checkout (registers the extension)
$GODOT --path godot                  # the main menu
$GODOT --path godot -e               # or open the editor
$GODOT --path godot -- --new-game    # the new-game screen
$GODOT --path godot -- --play --nation Britain --length short --ai greedy   # quick game
$GODOT --path godot -- --log viewer/samples/europe-1805-s5.jsonl            # the replay viewer
tools/godot_check.sh                 # headless checks
```

`tools/godot_build.sh --release` builds the optimised library instead. `tools/godot_export.sh`
makes a self-contained Linux build in `build/linux/` (and `build/strategy-game-linux-x86_64.tar.gz`)
with only what Europe needs (its map and shapes, `docs/rules-play.md`, the Europe sample log)
and runs its self-test (`./strategy-game.x86_64 --headless -- --smoke`); see its README.txt. Both
scripts honour `CARGO_TARGET_DIR`. Rebuild the library after changing Rust; the editor
hot-reloads it.

Main menu (over the map): New game (N), Load game (L), Replays (R), Recent logs, Quit. Options
after `--`: `--new-game`; `--play [--nation N] [--humans N] [--ai SPEC[,SPEC…]] [--length
short|middle|total] [--difficulty D] [--seed S]` (humans take the named nation or the first N,
AIs the rest, default greedy); `--log FILE [--pos N]`; `--screenshot FILE.png`; `--smoke`.

## New game

Game length (short: 7 VP, middle: 9 VP, total domination: no sudden death), the nation you play
("Play as"), each other great power's AI (MCTS 0.3 s, greedy, wolf, strong MCTS) or Human for hot
seat, the AI difficulty (off, easy, normal, hard, expert; default normal) and an optional seed.
Each nation shows its difficulty label and a blurb from the scenario data (`difficulty`,
`blurb`); without them the rows show just the nation.

## Playing

AI moves play back at the chosen speed (skip with `S`). The top bar is icons with the keys in
their tooltips: menu (`M`/`Esc`), fit (`F`), speed, skip (`S`), supply layer (`G`), income layer
(`I`), trail (`T`), diplomacy (`D`), log (`L`, show or hide) and rules (`H`); the treasury of the
player at the screen is always at the right. The side panel has the score table (simple: the
great powers' VP, provinces and treasury; "Full table": units and the minor powers too, with the
AIs' personalities), the turn's panel and the log (with its filter). The footer lists your
armies: units by type, level (★), marches left and supply where they stand; a click centres
and zooms the map on one and selects it.

Reinforce: click a ringed province to place infantry or raise cavalry and artillery
(shift-click: 1 infantry); "Bank the rest" keeps points in the treasury; reform, appeasing
unrest and subsidies show when offered; ships are built by clicking a ringed sea. Attack: click
an army (gold ring) or drag it, then a green province to march or a red one to attack (both
sides and the odds first); garrison attacks are battles too. Battles open the battle window
(dice, press on, retreat, join). Ships: click a sea to pick one of your groups, then a ringed
sea to sail or a coast to unload or land. Diplomacy (`D`): treaties, offers with payments,
subsidies, breaking a treaty. With two or more humans (hot seat), a cover asks the next player
to start their turn. Logs go to `runs/human/`; saves (Menu → Save) to `runs/saves/`.

Replay viewer: pan and zoom; `Left`/`Right` step, `Shift+Left`/`Shift+Right` previous/next
turn, `Space` play/pause, `Home`/`End`, `O` open a log (or drop a file on the window), `F` fit;
"Recent" lists the last 10 logs; tabs Log / Decision / Chart / Attitudes; "Retry from here"
plays on from the position shown. It opens any log, of any map or ruleset.

## Layout

- `scripts/main.gd`: the main menu, the quick start, the exported build's `--smoke` test.
- `scripts/europe.gd` (`Europe`): the map, presets, game lengths and nations (with their
  difficulty and blurb when the scenario has them) of the one game, and its requests.
- `scripts/map_camera.gd` (`MapCamera`): pan, zoom, fit to the area the UI leaves free.
- `scripts/replay.gd` (`scenes/replay.tscn`): the replay viewer. All state comes from
  `ReplayLog` (Rust): `state(pos)` per position, `texts()` for the log, `turn_starts()`.
- `scripts/badge_layer.gd`: army count badges, unit bars and army tags (`_draw()`, constant
  screen size), with hover targets for the counter tooltip.
- `scripts/battle_view.gd` (`BattleView`): the battle window's fixed layout and round animations.
- `tools/play_shots.gd`: screenshots of the play scene in a few states (needs a display).
- `scripts/trail_layer.gd`, `scripts/ship_layer.gd`: the turn trail and ship pills (`_draw()`).
- `scripts/chart_view.gd` (`ChartView`), `scripts/decision_panel.gd` (`DecisionPanel`): side tabs.
- `scripts/new_game.gd`, `scripts/play.gd`: the new-game screen and the play scene over
  `GameSession` (Rust: `crates/godot/src/game_session.rs`).
- `scripts/recent_logs.gd` (`RecentLogs`): the recent-logs list in `user://`.
- `scripts/map_view.gd` (`MapView`): builds the map nodes from `MapData`: a `Polygon2D` per
  filled piece (holes already cut by Rust), `Line2D` outlines, coasts and region borders, labels,
  sea cells under the land (shape maps with seas), the parchment overlay, value layers.
- `scripts/link_layer.gd`: `_draw()` for edges, nodes (maps without shapes), sea zones and links.
- `tests/smoke.gd` (the main menu, the quick start, every map through MapView: the replay viewer
  opens any log), `tests/replay_check.gd` (replays of every ruleset against the engine),
  `tests/play_check.gd` (the new-game screen and Europe games through the play scene): the
  headless tests run by `tools/godot_check.sh`.
  The replay check needs `REPLAY_FIXTURES`: the script plays fresh games with the current engine
  (`cargo run -p strategy-godot --bin replay_fixtures -- DIR`), which also writes the engine's
  re-simulated owners, armies, unit types and marshal territories at several positions to
  `DIR/reference.json`.
- `strategy.gdextension`: points at `bin/libstrategy_godot.so` (not committed).
