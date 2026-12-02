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
$GODOT --path godot -- --log viewer/samples/sample-game.jsonl   # the replay viewer (M2)
$GODOT --path godot -- --new-game                                # new-game screen (M4)
$GODOT --path godot -- --play maps/twin-seas.json --ai greedy,mcts:time_ms=500   # quick game
tools/godot_check.sh                 # headless checks: every map (M1), replays vs the engine (M2)
```

`tools/godot_build.sh --release` builds the optimised library instead. `tools/godot_export.sh`
makes a self-contained Linux build in `build/linux/` (and `build/strategy-game-linux-x86_64.tar.gz`)
and runs its self-test (`./strategy-game.x86_64 --headless -- --smoke`); see its README.txt. Both scripts honour
`CARGO_TARGET_DIR`. Rebuild the library after changing Rust; the editor hot-reloads it.

Command-line options for the map browser (after `--`):
`--map NAME` (part of the file name), `--maps DIR`, `--screenshot FILE.png`, `--screenshot-all DIR`.

```sh
$GODOT --path godot -- --map us-states --screenshot /tmp/us.png
```

Replay viewer options (after `--`): `--log FILE` (`.jsonl` or `.jsonl.gz`; relative to the shell's
directory), `--pos N`, `--root DIR` (repository root the log's `map_file` is relative to; default
the parent of `godot/`), `--screenshot FILE.png`. Without `--log` the map browser starts; `R` or
the "Replays" button opens the viewer on `viewer/samples/sample-game.jsonl`.

```sh
$GODOT --path godot -- --log runs/showcase/some-game.jsonl.gz --pos 400 --screenshot /tmp/r.png
```

## Controls

Map browser: wheel or pinch to zoom, drag (any button) to pan, `F` to fit. Hover for a
territory's name, region and neighbours; click to select (the id goes to the status bar and stdout).

Replay viewer: same pan and zoom. `Left`/`Right` step, `Shift+Left`/`Shift+Right` previous/next
turn, `Space` play/pause, `Home`/`End`, `O` open a log (or drop a file on the window), `F` fit.
"Recent" lists the last 10 logs opened (also "Recent logs" in the map browser; stored in
`user://recent_logs.cfg`). The slider scrubs, the speed menu sets the base delay (1 s, 0.4 s,
0.12 s, 0.03 s per action), scaled by the kind of action (`PACE` in `replay.gd`: marshal battles
2.5x, conquests 1.8x, failed battles 0.7x, other moves 0.5x). Clicking a line in the action log
jumps there.

Players are named by nation in scenario logs ("France (vengeful)"), otherwise "Player 2 — greedy
(vengeful)"; hover a name for the full agent spec. Scenario logs with victory cities add a VP
column. On the map, a gold-edged tag under the badge marks each marshal's army ("Masséna ⚔12";
several side by side), armies at sea sit next to their fleet's pill, and a small bar under the badge splits armies into infantry (white),
cavalry (gold) and artillery (dark red) where there is any cavalry or artillery. Hover a
territory for its owner, armies and unit mix, marshals and victory city. "Retry from here"
takes over the seat picked beside it from the position shown: a new game that replays the log
up to there with the same dice, then lets you play on (enabled for logs with a seed that replay
cleanly).

M3 viewer extras: the turn trail (arrows for attacks, marches, moves and naval actions, `+N` for
placements; older actions fade; `T` toggles), ship pills on sea zones (`⚓` fleets, `⛵`
transports, `(+N)` armies aboard; hover a sea), army pills under the badge (`⚔12+5`), and tabs
beside the log: Decision (the agent's candidates, plan and stats for the current line), Chart
(per-seat territories, armies, cards or income per turn; click to jump) and Attitudes (only for
logs with attitudes). The final position shows the result.

## Playing (M4)

"New game (N)" in the map browser (or `-- --new-game`) opens the setup: map, rules, difficulty,
seed and seats (human with a name, or an AI preset or free arena spec, checked as you type).
Quick start: `-- --play MAP [--ai SPEC,SPEC] [--humans N] [--seed S] [--rules JSON]`.

In a game: AI moves play back at the chosen speed (`S` skips to your turn). The right panel
says what to do; rings mark where you can click (gold: sources, red: targets, green: your
destinations). Placement: click a ringed territory (the spinner sets how many; shift-click
places 1). Attack: source, target, then 1–3 dice or Blitz (the odds are shown). Occupy and
fortify use a slider. `E` ends the phase, `Esc` cancels, `Enter` confirms. Card sets show as
trade buttons under your hand. With two or more humans (hot seat), a cover asks the next player
to start their turn; the AI moves since their last turn play after Start. Logs go to
`runs/human/` and open in the replay viewer (button at the end, or the Recent menu). Leaving the
game or closing the window stops it.

Naval maps (M5, phase 4): build ships in the reinforce phase by clicking a ringed sea. In the
attack phase click a sea (its shape on Europe, its marker elsewhere) to select one of your ship
groups there (the engine's groups: merge them or split ships off in the panel, both free), then
click a ringed sea to sail the group, a green coast to load, or a coast to unload or land (the
odds are shown before you confirm). Under the Napoleonic rules an army embarks from its sheet
(or by clicking a green sea), and a landing is an army battle in the battle window. With the
treasury, "Bank the rest" keeps unspent points for later turns.

Napoleonic rules and the Europe 1805 preset (M6): pick "Napoleonic Europe 1805" with the Europe
map in the new-game screen, or `-- --play maps/europe-naval.json --ai greedy,greedy,greedy,greedy,greedy,greedy
--rules '{"preset":"napoleonic-europe"}'` (you are France). In the attack phase click a
gold-ringed territory with your army to select it, then a green territory to march or a red one
to attack (both sides and the odds are shown first). Battles open a panel: press on, retreat, or
(before the fight) join with other armies in reach. With unit types, clicking a ringed territory
in the reinforce phase offers infantry, cavalry and artillery; occupy and fortify have a "By
type" toggle. Level-ups show as buttons. `G` shows how many armies each territory can feed
(forage), `H` the rules. Reform, appeasing unrest and subsidies appear in the reinforce panel
when the scenario offers them.

## Layout

- `scripts/main.gd`: map picker, input, tooltip, screenshots.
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
- `tests/smoke.gd`, `tests/replay_check.gd`, `tests/play_check.gd`: the headless tests run by
  `tools/godot_check.sh`.
  The replay check needs `REPLAY_FIXTURES`: the script plays fresh games with the current engine
  (`cargo run -p strategy-godot --bin replay_fixtures -- DIR`), which also writes the engine's
  re-simulated owners, armies, unit types and marshal territories at several positions to
  `DIR/reference.json`.
- `strategy.gdextension`: points at `bin/libstrategy_godot.so` (not committed).
