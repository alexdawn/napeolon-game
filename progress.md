# Godot prototype: progress (branch `godot`)

Plan: `docs/godot-plan.md` (milestones in section 5). How to build and run: `godot/README.md`.

Environment: `CARGO_TARGET_DIR=target-feat`, cargo at `~/.cargo/bin`, Godot 4.6.1 at
`~/Downloads/Godot_v4.6.1-stable_linux.x86_64`.

| Milestone | Status |
|---|---|
| M0 build + `play` split | done (the `play` crate is already a library; `session.rs`/`prompt.rs` have no HTTP code, `http.rs` is separate) |
| M1 map rendering | done |
| M2 replay | done (plus follow-up) |
| M3 full viewer set | done |
| M4 classic play | done |
| M5 naval play | done |
| M6 Napoleonic play | not started |
| M7 Linux export | not started |

## M3 (done)

- Rust (`crates/godot/src/viewer.rs`): trail marks per position (`ReplayLog.marks`), chart series
  (`chart`), attitudes (`has_attitudes`, `attitudes`), decision panel (`decision`). `Replay` is
  now incremental (`Replay::begin` + `push_line` + `finish`), for live play.
- GDScript: `trail_layer.gd` (arrows, placements, builds, sea battles; `T` toggles),
  `ship_layer.gd` (ship pills per zone and owner, sea hover lists them), army pills in
  `badge_layer.gd`, `chart_view.gd`, `decision_panel.gd`, tabs Log / Decision / Chart /
  Attitudes in the replay viewer, result banner at the end.
- Checks: `cargo test -p strategy-godot` (viewer tests), `tools/godot_check.sh` (238 + 187).

## M4 (done)

- `play::Session::abandon()` (and on drop): the game thread stops at its next line or prompt.
- `GameSession` (Rust, `crates/godot/src/game_session.rs`): start / poll / submit / abandon,
  redacted lines (seed stripped) through the incremental `Replay`, odds, new-game options.
- New-game screen (`--new-game`, or "New game (N)" in the map browser) and play scene
  (`--play maps/twin-seas.json --ai greedy,mcts:time_ms=500`). Hot seat cover with held AI moves.
- Logs: `runs/human/<timestamp>.jsonl`; "Open in the replay viewer" at the end.
- Checks: `tools/godot_check.sh` (238 + 187 + 32), `cargo test -p strategy-godot`,
  `cargo test --release -p play`.

Known gaps: "Retry from here" still disabled; no animation tweens.

## M5 (done)

- Build in ringed seas; ship groups (select a sea, untick to split); group sail / load /
  unload / land queued as per-ship actions; fleet battle and landing odds. `play_check.gd`
  plays naval games through the scene.

## M6 (in progress)

- Rust prompt fields done (`crates/play/src/napoleonic.rs`, tested against legal actions).
- Next: the play UI (armies, battle panel, joining, raise, typed occupy/fortify, forage
  overlay, rules help, reform/appease/subsidy, VP column).
