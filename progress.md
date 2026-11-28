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
| M4 classic play | not started |
| M5 naval play | not started |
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

## Next step

M4: `GameSession` in crates/godot over `play::session::Session`.
