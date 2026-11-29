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
| M6 Napoleonic play | done |
| M7 Linux export | done (Windows not done: no Rust Windows target / MinGW installed) |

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

Known gaps: no animation tweens.

## M5 (done)

- Build in ringed seas; ship groups (select a sea, untick to split); group sail / load /
  unload / land queued as per-ship actions; fleet battle and landing odds. `play_check.gd`
  plays naval games through the scene.

## M6 (done)

- Rust prompt fields (`crates/play/src/napoleonic.rs`), tested against the engine's legal
  actions under the Napoleonic rules and the Europe preset.
- `parse_rules` accepts the Napoleonic sections; scenarios may use all their seats; the HTTP
  API still refuses Napoleonic rules (frozen web page).
- Play UI: armies and marches with odds and attrition, battle/join panel, raise, typed
  occupy/fortify, level-ups, forage overlay (G), rules help (H), reform/appease/subsidy, VP.
- Try: `$GODOT --path godot -- --play maps/europe-naval.json --ai greedy,greedy,greedy,greedy,greedy,greedy --rules '{"preset":"napoleonic-europe"}'`

Known gaps: no dice animation; retreat destination and defender joins are the engine's.

## M7 (done, Linux)

- `tools/godot_export.sh`: release library (stripped), export with the 4.6.1 templates,
  `build/linux/` with maps, rules docs, sample logs, `runs/human/`; self-test `-- --smoke`;
  tarball `build/strategy-game-linux-x86_64.tar.gz`.
- `Paths.repo_root()`: exe dir in exported builds (or `STRATEGY_ROOT`).

## Retry from here (done, extra)

- `play::session::fork_request` + `Prefix` agents replay a log's first k actions with its
  seed; `GameSession.start_fork`; the viewer's button opens the play scene on the fork.

## Playtest quick wins (done, 2026-11-29)

From the Napoleonic playtest notes (`godot-play-test.md` on master). Client side only; no
engine rule changed.

**Join bug ("called in a marshal from Switzerland, nothing happened"): not an engine bug.**
`play::prompt::tests::offered_joins_commit_the_army` plays random Europe games and, at every
join the prompt offers, applies it: each one emits `army_joined` with the promised units, puts
the army among the attackers, spends its marches, and when it was the last candidate starts
the fight at once (35 joins checked, 29 as the last candidate). The UI gave no feedback: the
log said "joins the battle", the join panel vanished and the battle panel looked the same.
Now: the log line reads "Masséna marches to the guns from Switzerland (+N); the battle
begins" (highlighted), a dashed "+N" trail arrow runs from the joiner to the battle, and the
battle modal lists joined armies "(joined from …)" with the totals.

Done (numbers as in the task list):
1. New game: a Napoleonic preset on a plain map switches to the Europe map.
2. Red glow on the human's territories over their forage limit (tooltip says attrition).
3. "N points left" in a large gold label.
4. Cavalry/artillery buttons: "Cavalry · 2 pts (afford 4)" with a tooltip (the cap is what the
   points pay for, not a unit limit).
5. Score table: nation bold, personality small after it (the human's name for a human),
   minors small and grey, Cards column hidden when `card_bonus` is `none` (and the hand panel).
6. Rules modal: markdown converted to BBCode (headings, bold, italics, code, lists, tables).
7. Log follows the newest line (deferred `ensure_current_is_visible`); action text shows
   "Round N" (the game round) instead of the per-seat turn; the panel title shows the round.
8. Status line: "7 players + 13 minors".
9. End button in the bottom-right corner, apart from the panel, labelled "Finish attacking →",
   "End turn →"; with armies still able to march, the first press asks ("2 armies can still
   move: finish anyway?"), the second ends. Disabled while the battle modal is up.
10. Gold star on victory-city territories (play and replay viewer).
11. Income layer (I / "Income" button): scenario province values from the map file.
12. Unit bar length grows with the number of units, also under every army; navy pills get a
    fleet/transport strip whose length grows with the ship count.
13. Counters with an army are 1.3× larger, bigger marshal markers.
14./15. Battle modal over a dimmed, blocked map: both sides' armies and totals by type, odds in
    colour, each round's losses (red) and kills (green), join buttons, Fight / Press on /
    Retreat; when the battle ends a result ("Victory: X taken", "Repulsed at X", "Retreat
    from X") with the totals stays until Continue.
16. "Menu (M)" (Esc with nothing selected): Save, Load, Surrender, Main menu, New game,
    Replays. Save copies the session log to `runs/saves/` (or `$STRATEGY_SAVES`) with an index
    `saves.cfg`; Load replays its actions with the log's seed through the Retry fork
    (`start_fork`). Surrender: `GameSession.start_watch` (new, Rust) forks the log with every
    seat an AI and the scene watches. Leaving or surrendering with unsaved progress asks
    "Are you sure?" (Yes / Save first / No).
17. In the human's attack phase, spent marshals' markers and garrisons that can't attack are
    darkened; clicking one says "Masséna: no moves left this turn" / "this garrison can't
    attack anything from here this turn".
18. Project theme `godot/theme/main_theme.tres` (dark navy, parchment text, gold accents),
    generated by `godot/tools/make_theme.gd`, set in `project.godot`.
19. Drag a counter (army, attacking garrison, fortify source) onto a target: the counter
    follows the mouse; release = the click on the target. Click-click still works. A left
    press on a movable counter now drags it instead of panning (pan with other buttons or
    from elsewhere).

Limits: save/load keeps one human seat (a hot-seat save loads with the first human; others
become greedy, as Retry does). Surrender gives the seat to `greedy`.

Not done (rule changes, designed separately): undo before the first attack; moving units
between garrison and army; garrisons moving 1; one move-and-attack phase; provinces at zero.
Client notes for later: undo could reuse the save mechanism (fork the log at the first
action of the turn, i.e. `start_fork(log, k_turn_start, seat)`) with no engine change, as long
as no dice were rolled since; garrison/army transfer would be one more typed row in the army
sheet (the `_typed_row` widget) once the engine has the action; a single move-and-attack phase
only changes `end_label` and which prompt fields fill the panel.

Checks: `cargo test -p strategy-godot` 17 pass; `tools/godot_check.sh` 238 + 187 + 86 pass
(new: preset picks Europe, join visibility, battle modal, BBCode, labels, points label, drag
march, menu/confirm, save/load board equality, surrender plays on).

## Next steps

- Windows export: `rustup target add x86_64-pc-windows-gnu`, mingw-w64, a `windows.*` line in
  `strategy.gdextension`, a Windows preset.
- Animation tweens; dice animation in the battle panel; defender prompts (engine gap).

## Check status (final, 2026-11-28)

- `tools/godot_check.sh`: 238 + 187 + 60 checks pass.
- `cargo test -p strategy-godot`: 17 pass. `cargo test --release -p play`: all pass.
- `CARGO_PROFILE_RELEASE_OVERFLOW_CHECKS=true cargo test --release --workspace`: passes.
- `tools/godot_export.sh`: exported build passes its `--smoke` self-test.
