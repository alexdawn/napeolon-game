# Plan: a Godot front end for the Rust engine and agents

Status: accepted; M0, M1 (2026-11-27), M2 and its follow-up, M3, M4, M5, M6, M7 Linux (2026-11-28), playtest quick wins (2026-11-29), the phase 4 merge and playtest 2 UI items (2026-12-01), the balance-round merge (2026-12-02), the diplomacy screen, the standing-access merge and playtest 3 (2026-12-05), the Europe-only client and UI round 4 (2026-12-05) built on branch `godot`, see "Progress" below. Replaces the queued web-page work in plan.md ("Queued: Napoleonic rules for human players") if accepted.

Goal: a Godot 4 prototype that (1) replays game logs as well as `viewer/` does, then (2) plays every ruleset the engine has (classic, naval, Napoleonic, later the Europe scenario) with humans and AI seats. **Since 2026-12-05 the client plays only Napoleonic Europe 1805** (see "Europe-only client and UI round 4"); the replay viewer still opens any log, and the git tag `generic-engine-v1` marks the generic client. The Rust crates stay the only implementation of the rules and the agents. The arena keeps running headless from the same crates.

## Local environment

- Godot **4.6.1** stable: binary at `~/Downloads/Godot_v4.6.1-stable_linux.x86_64` (not on PATH), export templates in `~/.local/share/godot/export_templates/4.6.1.stable`. Your other projects (`~/rail`, `~/signal`) are GDScript on the GL Compatibility renderer, and `~/signal` already has a web export.
- Rust 1.100 stable at `~/.cargo/bin`.
- Current upstream: Godot 4.6.3 is the latest maintenance release, and 4.7 is in beta. godot-rust (**gdext**) is on the **0.5.x** line, which supports Godot 4.2 and later, 4.6 included.

## Progress

### M0 and M1 (branch `godot`, 2026-11-27)

Built and checked:
- **`crates/godot`** (package `strategy-godot`, lib `strategy_godot`, `cdylib` + `rlib`). Pinned `godot = "=0.5.6"` with feature **`api-4-6`**: gdext 0.5 ships prebuilt extension APIs selected by `api-4-2` … `api-4-7` features, so no libclang or Godot binary is needed to build. Any 4.6.x runtime works with it (the runtime banner shows `API v4.6.stable, runtime v4.6.1`). Triangulation uses `earcut = "=0.4.12"`. Depends only on `engine` for now.
- It is a workspace member but **not a default member**, so `cargo test` / `cargo test --release` at the root build and test only engine, ai, arena and play, as before. Build it with `cargo build -p strategy-godot` or `tools/godot_build.sh`; its unit tests run with `cargo test -p strategy-godot` (they need no Godot). A first debug build of gdext takes about 2 minutes.
- **`MapData`** (RefCounted): `MapData.load(map_path, shapes_path)` (empty shapes path: the sibling `.shapes.json` if present) goes through `engine::map::Map::load`. Exposes territories (name, region, label point, neighbours, coast seas), regions (name, bonus, members), adjacency, seas (name, position, neighbours, coasts), coast and sea-to-sea links, and from the shapes: rings, filled pieces (outer ring plus holes, triangulated in Rust), bbox, region-border and coast polylines, land edges vs sea lanes (the `shapes.js` analysis ported), `node_radius()` as the viewer sizes nodes, and hit tests `territory_at(pos)` (even-odd over rings, or nearest node on maps without shapes) and `sea_at(pos, radius)`. `MapData.list_maps(dir)` lists map files. Pure geometry lives in `crates/godot/src/geometry.rs` with tests, including one over every shaped map in `maps/` (triangle area matches the even-odd area; every label point hits its own territory).
- **`godot/`**: Godot 4.6 project, GL Compatibility. `strategy.gdextension` points at `res://bin/libstrategy_godot.so`, which `tools/godot_build.sh` copies there (so the project doesn't depend on the cargo target dir). The map browser (`scripts/main.gd`, `map_view.gd`, `link_layer.gd`) draws every map in `maps/` at load time: a `Polygon2D` per filled piece (holes cut, multi-part territories), `Line2D` outlines, coasts and region borders kept at constant screen width, region-coloured flat fills, labels that scale with zoom (region names when territory names would be too small), dashed sea lanes, sea zones as markers with coast and sea links, and the node-and-edge drawing (region halos, dashed cross-region edges) for maps without shapes. Pan (drag), zoom (wheel, pinch), `F` to fit, hover tooltip (name, region and bonus, neighbours, coasts), click to select (resolved in Rust). A picker switches maps.
- **Checks:** `tools/godot_check.sh` builds the library, imports the project and runs `godot/tests/smoke.gd` headless: every map loads, counts match the JSON (parsed separately in GDScript), node counts match (`Polygon2D` = pieces, `Line2D` = rings + border lines, labels), label points hit their territory, a click at the screen centre and the tooltip resolve. 238 checks pass. Screenshots of every map were taken with `-- --screenshot-all DIR` (needs a display; headless has no renderer).

How to build and run: see `godot/README.md`. In short: `tools/godot_build.sh`, then `$GODOT --path godot --import` once, then `$GODOT --path godot`.

Findings:
- Label anchors: the maps' own `x, y` already lie inside their shapes on every shaped map (tested), so no pole-of-inaccessibility pass was needed.
- Holes: 1 ring in Europe, 5 in Japan, none elsewhere. Earcut handles them; Godot's `Polygon2D.polygons` takes the triangles directly.
- `japan-provinces.shapes.json` has many shared borders whose vertices don't match exactly, so the coast/border analysis splits them into many short runs (2,646 `Line2D`s vs 439 for GB) and some inland borders draw as coast. The web viewer does the same; it is a data issue for the map builder, not a renderer one.
- 2D MSAA isn't supported on GL Compatibility (Godot warns), so lines are antialiased per draw call instead.
- Godot 4.6.3: upgrading is a binary swap (same `api-4-6` feature) plus new export templates (about 1 GB) for M7. Not downloaded yet.

### M2 (branch `godot`, 2026-11-28)

Built and checked:
- **`ReplayLog`** (RefCounted, `crates/godot/src/replay_log.rs` over the Godot-free `replay.rs`): `ReplayLog.open(log_path, repo_root)` reads `.jsonl` or `.jsonl.gz` (`arena::read_log`) and finds the map (`map_file` under the root, or above the log's directory). API, shaped for the future `GameSession`: `header()` (version, ruleset, players, scenario `nations`, marshal names, rules, result; **no seed**), `step_count()`, `line(k)` (seq, turn, round, player, phase, one-line `text`, the agent's one-line `summary`, `action` and `events` as log JSON; never the full decision trace), `texts()`, `line_players()`, `state(pos)` (owner, armies, cavalry and artillery, ships, marshals, current, turn, round, alive, per-seat territories, armies and card counts, game_over), `owners_at`/`armies_at`, `changed(pos)`, `turn_starts()`, `turn_at(pos)`, `get_warnings()`, `turn_ends_checked()`/`turn_ends_mismatched()`. Positions are `0..=step_count()` (0 is the setup); a checkpoint every 32 positions makes any seek at most 31 event applications.
- **Replay viewer** (`godot/scenes/replay.tscn`, `scripts/replay.gd`): owner colours (scenario nation colours when the setup line has `nations`, as the web viewer does), army count badges ringed when the last action changed them, a players table (territories, armies, cards; the seat to move marked, the eliminated faded), the action log (an `ItemList` with seat swatches, click to jump), the current line and the agent's summary, and a timeline: slider, start/end, step, previous/next turn, play/pause with four speeds, keys. Open with a file dialog, drag and drop, or `-- --log FILE`. Pan and zoom moved into `MapCamera`, shared with the map browser. The action text is a Rust port of the web viewer's `describeAction` (`describe.rs`).
- **Checks.** `cargo test -p strategy-godot`: every sample log replays with all its `turn_end` lines matching; the engine re-simulates the samples it still can and the fresh fixture games (classic, naval, Napoleonic rules, Napoleonic rules on the Europe map) and the event replay matches it at every position; gzip and unknown event kinds. `tools/godot_check.sh` now also runs `godot/tests/replay_check.gd`: the `replay_fixtures` binary plays the four fixture games and writes the engine's owners and armies at 11 positions each; `ReplayLog` and the replay scene (badge numbers, polygon colours, slider, log selection) must match at all of them, plus stepping, turn jumps, clamping, playback pacing, no `seed` anywhere in what GDScript receives, and every sample log opening cleanly. 238 + 89 checks pass.

Decisions:
- **The replay applies the logged events; it does not re-simulate from the seed.** That needs no seed and no rules, it is the shape live play must have anyway (a client applies redacted events; "Keeping network multiplayer possible"), and it also replays logs the current engine can no longer re-simulate: only 3 of the 8 samples still re-simulate (the four naval samples were played under older naval phase rules and hit an illegal action partway; `sample-game.jsonl` has an old `rules` format), yet all 8 replay from their events with every `turn_end` matching. Re-simulation (`replay::resimulate`) is kept as the test oracle only, outside the GDExtension API. This replaces the plan's "re-run through `GameState::apply`" for the viewer; it is the same event model `arena features` already uses.
- **Unknown event kinds are skipped for the board, with a warning, and still shown in the text.** The Europe branch's `europe-1805-s5.jsonl` (15 seats, nation colours, `trade_income` and `reformed` events this branch doesn't know) opens with 89/89 `turn_end` checks passing.
- `crates/godot` now depends on `arena` (for `read_log` and `play_match`) and `ai` (fixture games), as section 2 planned. Still not a default member.
- The position label shows the board's turn (after an `end_turn`, the next player's turn).

Findings:
- **Debug-build overflows in `ai`:** `s.armies[t] - 1` underflows on a territory with 0 armies in `greedy_invasion.rs:394`, `greedy_naval.rs:175` and `wolf.rs:154/169`. Debug `cargo test` (without `--release`) fails 12 tests in `ai`, `arena` and `play` because of it, on this branch and before M2; `cargo test --release --workspace` (the README's command) wraps silently and passes, but the wrapped value may skew those agents' choices in release play. The naval fixture therefore plays greedy with `invasions=false`. Not fixed here (it changes agent behaviour, so it belongs on master with a rerun of the affected results).
- Seeking is instant on the longest logs tried (2,758 actions on the archipelago map, 2,328 on the Europe fixture); building the `ItemList` of a few thousand lines is the slowest part of opening a log and is still well under a second.

Open questions (M2), answered by the user on 2026-11-28 and built in "M2 follow-up" below: nation names plus personality in the text and table, pacing by event type, a recent-files list and a disabled "retry from here" hook.

### M2 follow-up (branch `godot`, 2026-11-28)

Master merged in (difficulty levels, fixed cards as standard, Europe phases 1 and 3). The merge was clean; only the geometry test needed `MapDef.scenarios`. Built and checked:
- **Scenario events:** `trade_income`, `reformed` and the `reform` action are now engine events, so the Europe sample replays with no warnings. `ReplayLog.header()` adds `scenario`, `victory_cities` `[{territory, city}]`, `victory_vp` and `trade_zones`; `state(pos)` adds `vp` per seat (victory cities owned, 1 VP each), `income` (from the latest `turn_end`), `trade` (trade income at the seat's latest turn start) and `reformed`. The action text says "France +2 trade from Atlantic", "took Paris (VP)", "reforms (5 points)" / "the reform failed", "game over (victory)". The players table gets a VP column (and "9 VP wins" in its heading) when the log has victory cities; hovering a city territory names it.
- **Player names (user answer 1):** `header().players[]` has `label` for the table ("France", "France (vengeful)", "Sweden (minor)", "France (Alex)" for a human; without nations "Player 2 — greedy (vengeful)", the difficulty when there is no personality, a human's own name), `short` for the action text ("France", "Player 2 (greedy)") and `spec` (seat name, agent, pretty config JSON) shown as the table row's tooltip. Also `personality`, `difficulty`, `minor`.
- **Pacing (answer 2):** `ReplayLog.line_paces()` classifies each line in Rust (`replay::pace_of`): `marshal_battle` (an `army_battle`, or a battle from a marshal action), `conquest` (any owner change: a conquering attack, march or landing), `battle` (nothing taken), `move`, `other`. `replay.gd` holds a line for `SPEEDS[speed] * PACE[class]`, with `PACE = {marshal_battle 2.5, conquest 1.8, other 1.0, battle 0.7, move 0.5}` as constants at the top of the script. Note that in classic rules ownership changes on the attack (`conquered`), so the slow line is the conquering attack and the following `occupy` is a quick move.
- **Recent logs (answer 3):** `scripts/recent_logs.gd` (`RecentLogs`, a ConfigFile at `user://recent_logs.cfg`, newest first, 10 at most, missing files dropped). A "Recent" menu in the replay viewer and a "Recent logs" menu in the map browser (which opens the replay scene on the chosen log through `replay.gd`'s static `pending_log`). No `runs/` browser (optional, not built).
- **Retry hook (answer 3):** under the players table, a seat picker and a visible, disabled "Retry from here" button (tooltip "Coming soon: …"). `replay.gd` has `signal retry_requested(log_path, action_index, seat)`, `retry_request()` (returns `{log_path, action_index (= position, actions applied), seat, turn, label}`) and the stub `request_retry()` that emits it. Nothing listens yet. See "Retry from a replay position" below.
- **Marshals and unit types on the map (playtest request):** a marshal marker (a gold-ringed disc in the owner's colour at the badge's upper right, with the marshal's initial, an unnamed army's number, or the count when several share a territory); the hover lists the marshals by name. Where a territory has cavalry or artillery, a small bar under the badge splits the count into infantry (white), cavalry (gold) and artillery (dark red); the hover gives the exact mix. Both are drawn at a constant screen size like the badges.
- **Bug (playtest):** `Nonexistent function 'handle' in base 'Nil'` at `main.gd:88`. With `--log`, `main.gd` switches to the replay scene before creating its camera, so any input event in that frame (a mouse move, the window closing) hit a null camera. `main.gd` now turns off unhandled input in that mode, and both scenes skip input when the camera is missing, outside the tree, or the scene is being freed.
- **Checks:** `cargo test -p strategy-godot` adds the Europe sample (all events known, VP follow the city owners, trade income, nation labels), labels without nations and for humans, the pacing classes, and compares unit types and every marshal's territory with the engine at every position (fresh fixtures and the samples that re-simulate). `replay_fixtures` now writes cavalry, artillery and marshal territories to `reference.json`, and `replay_check.gd` checks them in `ReplayLog` and in the scene's unit bars and marshal markers at every reference position, plus labels and specs, pacing classes and durations (paced playback advances exactly as the per-line delays add up; the speed scales them), the retry button and its data and signal, VP in the state and the table, the recent list (order, dedupe, cap, missing files, menu, the map browser opening a recent log), and input with no camera or a camera being freed in both scenes. 238 + 142 checks pass; the full workspace tests pass with overflow checks on.

Findings (follow-up):
- **Unit types after naval loads drift.** `loaded` events carry no unit types ("naval cargo stays untyped") and the engine's `raise` may put new cavalry or artillery into a marshal's army without saying so, so after a load the engine trims the garrison's types (`fix_kinds`) in a way events can't reproduce exactly. The replay trims artillery first like the engine but can differ by a unit or two on that territory (first seen at position 496 of `europe-1805-s5.jsonl`). Owners, totals and marshal positions stay exact. Engine-side fix when the Napoleonic rules meet naval maps: typed `loaded` events, or a `units` field on `placed` saying how many went into which army.
- The marshal objects' `units` are only refreshed at `turn_end` snapshots (events don't carry army sizes), so the hover names marshals but doesn't give army sizes.

### M3 (branch `godot`, 2026-11-28)

The section-3 table, stopped there (no analysis extras). Built and checked:
- **Rust (`crates/godot/src/viewer.rs`, Godot-free):** `marks(pos)`: the trail of the turn being shown up to the current action, as `trail.js` builds it (attack with losses, conquest and occupation merged, placements, moves, fortifies, marshal marches with their battle, sailing, loading, unloading, landings, ship builds, sea battles), with outcome, label (`+3`, `×2 ✓ →4`, `⚔9 ✗`), emphasis (older actions fade) and a slot for parallel arrows. `chart()`: per-seat series of territories, armies, cards and income from the `turn_end` lines. `attitudes_at(pos)`: the latest attitude snapshot as rows (AI → seat, beta, label with the `ai::attitudes` thresholds, the latest incident's reason). `decision_view(k)`: headline, events as text, agent, summary, candidates with action text, scores and the chosen one, the plan JSON, stats and other fields. `ReplayLog` exposes them as `marks`, `chart`, `has_attitudes`, `attitudes` and `decision` (decision traces only reach the replay viewer; live play keeps using redacted lines).
- **`Replay` is incremental:** `Replay::begin(header, setup)`, `push_line(v)`, `finish()`. Reading a file uses it; live play (M4) feeds the session's redacted lines through it, so the play screen gets the same board, text, trail and pacing as the viewer.
- **GDScript:** `trail_layer.gd` (curved arrows in the acting seat's colour, dashed for repelled attacks and sailing, labels; `T` or the "Trail" box toggles), `ship_layer.gd` (one pill per zone and owner, `⚓2 ⛵1 (+5)`; hovering a sea lists them), army pills under the badge (`⚔12+5`, from the marshal objects), and the replay viewer's right panel becomes tabs: Log, Decision (`decision_panel.gd`, a `Tree`), Chart (`chart_view.gd`, a `_draw()` line chart with a metric picker, a position marker and click-to-seek) and Attitudes (hidden for logs without them). A result banner shows at the last position.
- **Checks:** `cargo test -p strategy-godot` adds trail invariants over four samples (every mark belongs to the turn shown, a conquering attack is a conquered mark), chart points per `turn_end`, attitude labels, decision candidates, and incremental vs batch replay. `replay_check.gd` adds the trail layer against `marks`, ship badges against the state, the trail toggle, chart points, metrics and click-to-seek, the decision headline and candidates, the attitudes tab, the result banner and army pills. 238 + 187 checks pass.

### M4 (branch `godot`, 2026-11-28)

Built and checked:
- **The `play` split** was already in place: `crates/play` is a library whose `session`, `prompt`, `attitudes` and `api` modules have no HTTP code (`http.rs` and `main.rs` are the server). `crates/godot` now depends on `play`. One addition there: **`Session::abandon()`** (also on drop) sets a flag that makes the log tee fail, so `play_match` stops at its next line, and drops the human channels, so a waiting human seat unwinds with the existing `Abandoned` payload. Previously an AI-only stretch played on after the session was dropped. Test: `abandon_stops_the_game` in `crates/play/tests/scripted.rs`.
- **`GameSession`** (`crates/godot/src/game_session.rs`): `start(new_game, repo_root, runs_dir)` takes the `POST /api/new` fields and logs to `runs/human/<timestamp>.jsonl`; `poll()` (never blocks) returns `{added, steps, prompt, prompt_id, finished, error}`; `submit(action, prompt_id)` takes log action JSON; `abandon()`; plus `options()`, `validate_spec()`, `validate_rules()` for the new-game screen and `attack_odds(att, def)`. It keeps the session interface: the client side (`Client`, Godot-free and tested) consumes only the session's redacted lines (card draws hidden, decision traces cut to the summary), removes the header's seed, and feeds them through the incremental `Replay`, so `header()`, `state(pos)`, `line(k)`, `changed(pos)`, `marks(pos)` have the same shapes as `ReplayLog`'s. Every `#[func]` that calls into the engine runs under `catch_unwind`. A redacted `card_drawn` (card null) still counts a card in the replay.
- **New-game screen** (`scenes/new_game.tscn`, `scripts/new_game.gd`): map, rules preset (standard fixed cards, escalating cards, the Europe presets, custom JSON checked live), difficulty, seed, 2–8 seats, each human (name) or AI (presets incl. greedy, wolf, hahn, MCTS; or a free spec checked live with `validate_spec`). Scenario maps fix the seats to the major powers, labelled by nation.
- **Play scene** (`scenes/play.tscn`, `scripts/play.gd`): the replay viewer's map layers (badges, trail, ships), players table, prompt panel, hand and trade buttons, action log. AI lines play back one per paced delay (the viewer's pace classes; Slow / Normal / Fast / Instant; `S` skips to your turn); a human's own lines apply at once; input waits until playback reaches the prompt. Classic phases from the prompt's ranges: placement (count spinner, shift-click 1), card trades (forced trades first), attack (source, target, then 1–3 dice or blitz with P(conquer) and expected survivors), occupy (slider), fortify (source, target, slider), `E` ends the phase, `Esc` cancels, `Enter` confirms. Rejected actions show the engine's reason and keep the prompt. The end shows the result with "Open in the replay viewer". Leaving the scene or closing the window abandons the game. Quick start: `-- --play maps/twin-seas.json --ai greedy,mcts --humans 1`.
- **Hot seat** (user decision 7): with two or more humans alive, after a human's `end_turn` the following AI lines are held; when the next human's prompt arrives an opaque cover ("Start Bea's turn") hides board, hand and log; Start releases the held AI moves (paced), then the turn begins. No cover in setup.
- **Checks:** `cargo test -p strategy-godot` plays a scripted human against two AIs through `Client` (client replay equals the log file's at every 5th position, no seed or card identity reaches the client, the file keeps both). `godot/tests/play_check.gd` (run by `tools/godot_check.sh`): the new-game screen (defaults valid, bad spec disables Start, scenario seats), a scripted human against greedy and MCTS through the scene's own click and button handlers to the end (board equals the session's, every line logged, result shown, the log replays in `ReplayLog` with the same final board, no seed anywhere in GDScript), hot seat (a cover before each human turn and none in setup, nothing advances under it), rejection of an illegal action, abandon, and bad requests. 238 + 187 + 32 checks pass.

Not done in M4: "Retry from here" (still the disabled hook); per-seat redaction beyond what `play::session::redact` does (all draws hidden; the hand comes in the prompt); no animation tweens (badges and arrows update per line).

### M5 (branch `godot`, 2026-11-28)

Naval play on maps with seas, from the prompt's `build` and `ships` fields (no Rust changes needed):
- **Build:** in the reinforce phase the seas where ships can be bought are ringed; clicking one shows "Build fleet (cost)" / "Build transport (cost)" (city-only recruiting's cost factor included, and a note when a fleet there would sink enemy transports).
- **Ship groups (user decision 8):** the map shows one counter per sea and owner (`⚓2 ⛵1 (+5)`). In the attack phase, clicking a sea with own ships selects them all as a group; the panel lists each ship (kind, moves left, cargo, "loaded this turn") with a checkbox, and unticking splits the group. The rings show what the selected ships can do: seas to sail to (red when a fleet battle or sinking follows, with P(win) listed), coasts to load from (green), coasts to unload on (green) or land on (red, with the landing odds and a confirm step). One click moves, loads or unloads the whole group; underneath it is one engine action per ship (`move_ship`, `load` filling transports in order, `unload`), queued and submitted one prompt at a time, each rechecked against the new prompt (the queue stops if an option disappears, e.g. after a sea battle). The group stays selected in its new sea. When the engine gets combined fleet moves (Europe phase 4) the queue becomes one action and the UI stays.
- **Checks:** `play_check.gd` plays a naval game with a scripted human that builds, selects groups, sails, loads and lands through the scene's handlers (all four action kinds appear in the log, which replays cleanly), and a game where a two-ship group sails with one click (two `move_ship` lines to the same sea, group still selected).

### M6 (branch `godot`, 2026-11-28)

Built and checked:
- **Rust prompt work (`crates/play/src/napoleonic.rs`, flattened into `Prompt` as `nap`):** `marches` (each army that can march: units by type, marches left, skills, wins, and per neighbour either a friendly move with the attrition the destination would take, or an attack with `preview_battle_kinds` sides and the typed P(win)), `level_ups`, `battle` (both sides by army and by type, round, `battle_p_win`, the armies that may still join with their spare units, whether retreat is offered), `raise` (unit costs and sites with their cost factor), `reform`, `appease` (max and needed), `subsidies` (per target, the most allowed: probed with `GameState::check`), and `forage` (each territory's forage limit). The classic fields learn the marshal rules: `attack[].max_dice` and `units` from `attack_units` (free garrison), `occupy.max` from `occupy_max` plus `occupy.kinds` (movable units by type), and in the fortify phase one-step garrison moves with a per-destination `maxes` (garrison room) and `kinds`. `all_actions()` covers all of it, and the new test `napoleonic_prompt_matches_rules` plays random games under the Napoleonic rules on Twin Seas and under the Europe 1805 preset, checking at every step that each offered action is legal and each legal action is offered (marches, attacks, battles, joins, level-ups, raises, typed occupies and reforms all came up).
- **`play` session:** `parse_rules` accepts the Napoleonic sections (they were rejected because default sections are not serialised, so the known-key check missed them), and a scenario may have all its seats (Europe 1805 has 20 with the rebel seats; free games stay at 2–16). The HTTP API still refuses the Napoleonic rules, keeping the frozen web page at classic and naval (section 6).
- **Play UI:** attack phase: gold rings mark armies and garrisons that can attack; clicking an army's territory selects it (several forces there: a choice of buttons, including the garrison); the army sheet shows units by type, marches left, movement, supply and wins, and the targets list attacks with P(win) and moves with "−N attrition"; green targets march at once, red ones show both sides by type and the odds before "March to battle". **Battle panel** (battle and join phases): both sides by army and type, round, P(win if fought to the end), the last line (the round's losses), Press on / Retreat, or in the join phase "Join with Ney (4 from Hanover)" per army and Fight. **Unit types:** with `raise`, a placement click selects the territory and offers infantry, cavalry and artillery with costs (away-from-home factor included); occupy and fortify get a "By type" toggle with infantry/cavalry/artillery spinners (`occupy_units`, `fortify_units`). **Level-ups** appear as "+movement / +supply" buttons in any phase they're offered. **Forage overlay** (`G`): each badge gets its forage limit, red when the territory holds more. **Rules help** (`H`): the Napoleonic and naval rules documents in a dialog. **Scenario:** Reform (cost), Appease (amount, defaulting to what keeps unrest below revolt), Subsidy (target and amount), a VP column, nation names; seats with nothing on the board (rebels before they rise) are hidden from the table. Marshal markers and army pills as in the viewer; the hover adds the unit mix, armies, victory city and forage.
- **Checks:** `play_check.gd` plays two Napoleonic games on Twin Seas with a scripted human using the scene's handlers (marches, march attacks, press on, retreats, joins, raises, typed occupies, level-ups), checks the logs replay, the forage overlay and the rules dialog, and plays 60 human moves of the Europe 1805 preset as France (VP column, nation names). 238 + 187 + 53 checks pass; `cargo test --release -p play` passes.

Not done in M6: per-round dice animation (the panel shows the round's result line); the retreat destination is the engine's choice (the action has no destination); the defender's joins follow the standing rule (no defender prompt, a known engine gap); typed odds for garrison attacks use the classic table.

### M7 (branch `godot`, 2026-11-28): Linux export

- **`tools/godot_export.sh`** builds the release library, exports with the installed 4.6.1 templates (`godot/export_presets.cfg`, preset "Linux", x86_64, pck embedded, `tests/` excluded), strips the library's debug info (105 MB to 7.5 MB), and lays out `build/linux/`: `strategy-game.x86_64`, `libstrategy_godot.so` next to it, and the data the Rust side reads from disk with real paths (`maps/*.json`, `docs/rules-*.md`, `viewer/samples/*.jsonl`) plus `runs/human/` for logs and a `README.txt`. It then runs the exported binary's self-test headless and packs `build/strategy-game-linux-x86_64.tar.gz` (30 MB). `build/` is ignored by git.
- **`Paths.repo_root()`** (`scripts/paths.gd`): the repository root when run from the source tree, the executable's directory in an exported build (`OS.has_feature("template")`), or `STRATEGY_ROOT`. Every scene uses it instead of `res://..`.
- **`-- --smoke`** (in `main.gd`): loads every map, replays `sample-game.jsonl`, plays an AI-only game (greedy against MCTS) through `GameSession` to the end, exits 0 on success. The exported build passes it (13 maps, 713-action replay, a finished game); the exported map browser renders (screenshot checked).
- **Windows: not done.** Neither the `x86_64-pc-windows-gnu` Rust target nor a MinGW linker is installed here (the Windows export templates are). The path: `rustup target add x86_64-pc-windows-gnu`, install `mingw-w64`, add `windows.release.x86_64 = "res://bin/strategy_godot.dll"` to `strategy.gdextension` and a Windows preset; `Paths` and the scripts are already platform-neutral.

### Retry from a replay position (built 2026-11-28, after M7)

Built as proposed below, by re-simulating from the seed inside the Rust session:
- `play::session::fork_request(root, log, k, seat, name)` builds a `NewGame` from the log's header (map, rules, seed, seats: agent specs from the seat names, personalities and difficulty from the configs; the retried seat becomes a human, other human seats `greedy`) with `fork: {log, actions: k}`. `Session::start` then wraps every agent in a `Prefix` agent that plays the log's first k actions from a shared queue before the inner agent decides; events still reach every agent, so attitude trackers resume as if they had played. Same seed, same actions: the same dice and the same events (test `fork_replays_the_prefix` compares them action by action). The new log's header gets `forked_from: {log, action_index}`.
- `GameSession.start_fork(log_path, k, seat, name, root, runs)` and `fork_prefix()`; `ReplayLog.can_retry()` (the header had a seed and the replay was clean; the seed itself never reaches GDScript). The viewer's "Retry from here" button is enabled for such logs and opens the play scene, which shows the replayed lines at once and hands over at position k. Logs the current engine can't re-simulate fail in the game thread with an illegal-action error, shown in the play scene.
- Checks: `play_check.gd` forks the solo game at a position where seat 1 moves (prefix shown at once and equal to the original, the human prompted as seat 1, `forked_from` in the log) and opens the fork from the viewer's button.

The original analysis:

The UI hook exists (above). The engine side will need a full `GameState` at action index `k` with seat `s` handed to a human, which the event replay does not give: `Board` has owners, armies, unit types, ships, marshal positions and card *counts* only. Missing for a real game:
- **Cards:** each hand's cards (`hands`), the `deck` order and `discard`, `trades` (the trade-in count, for escalating sets), `conquered_this_turn` (card earned). `card_drawn` events name the card, but the deck order comes from the seeded shuffle.
- **RNG state:** the dice and card streams (`RngDice { rng, cards }`) as they stand after `k` actions. Never sent to a client; the server rebuilds it.
- **Turn state:** `phase` (including `Occupy { from, min }`, setup placement, a pending `battle: ArmyBattle` between `march_army` and its resolution), `pool`, `setup_pool`, `fresh`, `elimination_order`, `next_ship_id`, ships' `moves_left`/`moved`/`loaded_turn`, full marshal records (units by type, `moves_left`, skills, `pending`, `wins`, `away`), scenario `reformed`.
- **Agent state:** the other seats' agents must resume as if they had played the game: attitude agents keep grudges and trust updated by `notify(events)` / `observe(before, after)`; MCTS keeps nothing between moves but needs its config. Agents are rebuilt from the header's `agent` and `config` and fed the events of actions `1..k` in order.

The simplest route: **re-simulate in Rust from the header's seed up to action `k`** (`replay::resimulate` already does this as a test oracle and checks every logged event), which yields the exact `GameState` and `RngDice`, while feeding the same events to freshly built agents. This works for logs of the current engine version (the user decision on old logs applies), keeps the seed inside the Rust session, and continues with new dice after the fork, so the retry is a new game logged under `runs/human/` with a `forked_from: {log, action_index}` header field. A `GameSession::from_log(path, k, human_seat)` constructor is the natural API; the UI then opens the play screen with it.


## 1. Integration options

| | (a) gdext native library | (b) Godot as a client of `play` | (c1) WASM web build | (c2) headless sidecar |
|---|---|---|---|---|
| What it is | `engine`, `ai` and the session code linked into a `cdylib` that Godot loads. GDScript calls Rust classes. | Godot talks HTTP (or a new WebSocket) to `cargo run -p play`, like `play.html` does. | (a) compiled to `wasm32-unknown-emscripten` for a Godot web export. | (b), but Godot starts and stops the `play` binary itself (`OS.create_process`), talking over stdin/stdout or localhost. |
| Effort to first game | Medium: bindings plus a build setup. | Low: the API exists. But Godot has to rebuild the JS replay state (`log.js`, `naval.js`, `armies.js`, about 1,100 lines) in GDScript. | (a) plus nightly Rust, `-Zbuild-std`, Emscripten 3.1.74, two builds (threads and no threads). | (b) plus process management and packaging two binaries. |
| Performance and threads | Native speed. MCTS runs on a plain Rust thread, so the UI never blocks. | Native speed in the server. Polling or long-poll latency is fine for a turn-based game. | Single thread unless the page is cross-origin isolated (threads build). Expect MCTS to be 1.5–3x slower. Small think times hide it. | Same as (b). |
| Determinism and logs | `play_match` and the log writer are reused unchanged, so logs are the same as in the arena. Replays can run through the engine itself instead of a second, hand-written state model. | Same logs. The replay state is a third implementation (Rust, JS, GDScript). | Same as (a). Logs have to go to `user://` and then to a download, since there is no filesystem. | Same as (b). |
| Debugging | Two languages in one process. A Rust panic would abort Godot, so catch it at the boundary. Hot reload works (`reloadable = true`). | Easy to debug each side apart (curl the API). | Hardest: browser consoles, wasm stack traces. | Like (b), plus process lifecycle bugs. |
| Desktop and web | Linux and Windows native: one `.so` and one `.dll`. No web on its own. | Desktop only in practice. A web build would need a hosted server. | Web only. Pairs with (a). | Desktop only. |
| Single source of truth | Yes. Everything is Rust: legal moves, prompts, odds, replay. | Rules yes, replay state no. | Yes. | Rules yes, replay state no. |

**Recommendation: (a) gdext**, with a thin Rust crate `crates/godot` (a `cdylib`) that depends on `engine`, `ai`, `arena` and `play`. It is the only option where the GDScript side has no game logic at all: the prompt, the odds, the replay state and the redaction all come from Rust. Plan for (c1) as a later, optional milestone: the crates are nearly WASM-ready (see the risks), and none of the design below stops it. Keep (b) as a fallback: if the gdext build becomes a pain in week one, the same Godot UI can talk to `play` over HTTP, because the GDScript layer only sees `Dictionary` and `Array` values in the same shape as the existing JSON API.

Small refactor first: move `Session`, `HumanAgent`, `Tee`, `redact` and `Prompt` so they don't depend on the HTTP code. They nearly are already (`api.rs` is "independent of the transport"). `crates/play` then becomes a library used by both the HTTP server and `crates/godot`. There is no fork of the session logic.

## 2. Architecture

```
Godot (GDScript): scenes, input, animation, panels
   │ calls / signals: Dictionary and Array values, PackedInt32Array for per-territory arrays
crates/godot  (gdext cdylib, about 600–900 lines)
   │  GameSession, ReplayLog, MapData, OddsTable classes
crates/play   (Session, HumanAgent, Prompt, redact, attitudes): unchanged logic
crates/arena  (play_match, log writer)   crates/ai   crates/engine
```

### Classes exposed to GDScript

All are `#[derive(GodotClass)] #[class(base=RefCounted)]`, with only plain data crossing the boundary.

- **`MapData`**: `load(map_path, shapes_path) -> MapData`. Returns the territories, regions, seas, adjacency, coasts and sea lanes, plus the shape rings as `PackedVector2Array`s. It also does the work `shapes.js` does today: which adjacencies are land borders and which are sea lanes, and a label anchor per territory (the pole of inaccessibility, worked out in Rust once).
- **`GameSession`** (live play) wraps `play::Session`.
  - `start(new_game: Dictionary) -> Error|OK`, which takes the same fields as `POST /api/new`.
  - `poll() -> Dictionary`, called from `_process`. It never blocks and returns `{lines, prompt, prompt_id, finished, error}`, like `Session::snapshot(since, None)`.
  - `submit(action: Dictionary, prompt_id) -> String` (empty means accepted). The action uses the log's action JSON (`{"kind":"blitz","from":4,"to":7}`), so actions, logs and prompts share one vocabulary.
  - `state_view(seat) -> Dictionary`: the redacted current state for drawing (owners, armies, unit mix, ships, armies of marshals, battle in progress).
  - `abandon()`.
  - Optionally, a signal `changed` emitted with `call_deferred` from the game thread, so idle frames don't need to poll. Polling a mutex at 60 Hz costs nothing, though, so start with `poll()`.
- **`ReplayLog`** (viewer): `open(path)`, which handles `.jsonl` and `.jsonl.gz` (add `flate2`), then re-runs the actions through `GameState::apply` with `RngDice::for_game(seed)`, the way `arena features` already does (`rows_from_log`, which reports divergence). It keeps a `GameState` checkpoint every N actions, so `state_at(pos)` and `seek` are cheap. It also returns `lines()` for the log panel, `turn_starts()` for the timeline, `chart_series()` from the `turn_end` lines, and `marks(turn)` for the trail. **This retires `log.js`, `naval.js`, `armies.js` and `trail.js` as state code.** Fallback: when the replay diverges (old logs, older engine versions), switch to applying the logged events, a port of `applyEvent`, or just refuse and say why. Decide after testing the sample logs (`viewer/samples/*.jsonl`).
- **`OddsTable`**: `battle(att, def) -> {p_win, expected_survivors}`, plus the typed, naval and landing odds the prompt already uses (`fleet_battle_outcome` etc.).
- **Prompt**: not a class. `poll()` returns `play::prompt::Prompt` as a `Dictionary`, using serde to JSON and then to `Variant` (one helper, `json_to_variant`). The prompt already carries ranges (`place.max`, `occupy.min/max`, `attack[].max_dice`, `fortify[].max`, `ships[]` with moves and loads), so GDScript only maps clicks to the ranges it's given. The Napoleonic fields (march targets, join choices, battle state, raise limits, typed occupy and fortify) go into `Prompt` in Rust, for both front ends.

### Threads and pacing

- `play_match` already runs on its own `std::thread` with `HumanAgent` blocking on a channel. Keep exactly that. The game thread never touches a Godot object, which is gdext's main threading rule, and the reason we don't need gdext's `experimental-threads` feature. MCTS can use its own threads freely.
- Pacing stays a UI concern, as on the play page today: the session produces AI lines as fast as the agents decide, and GDScript queues them, playing one every 0.7 s (longer for conquests). It offers speeds (slow / normal / fast / instant) and "Skip to my turn" (`S`). Human input stays disabled until the queue reaches the live prompt. A human's own actions apply at once.
- Tweens animate an army count changing, a march arrow drawing and a ship sailing. The queue makes each step's animation finish, or get cut short, before the next one.

### Hidden information and hot seat

- Redaction already lives in Rust (`play::session::redact`): opponents' drawn cards become null, and decision traces shrink to the one-line summary. Godot only ever receives `ui_lines`. The log file on disk keeps everything.
- The prompt carries only the prompted seat's hand. `state_view(seat)` leaves out other hands, keeping only counts.
- Hot seat cover: with two or more human seats, a full-screen `CanvasLayer` ("Start Alice's turn") appears before each human prompt, except in setup, as on the web page. The hand panel is hidden while the cover is up. The AI playback that comes before it plays under the cover, or shows only after "Start", as a setting.
- AIs still see the whole state (a known limit, noted in `docs/tasks/human-player.md`). That is unchanged by Godot.

### Map JSON and shapes to scenes, procedurally at load time

- One `Map` scene (`Node2D`), built by `MapBuilder.gd` from `MapData`, with no hand-made scene per map:
  - Each territory is a `Polygon2D` per ring, with the owner colour as a modulate. Holes need `Geometry2D.triangulate_polygon` with care: use `Geometry2D.clip_polygons` for the rings with holes. There are only a few (lakes), and Rust can pre-flag them. A `Line2D` draws each border. Border width scales with zoom using a shader or `width_curve`, or by redrawing on zoom change.
  - Each picking area is an `Area2D` with a `CollisionPolygon2D` per ring, or point-in-polygon in Rust (`MapData.territory_at(pos)`). That is cheaper on Europe's 12,500 vertices and avoids 60+ physics bodies, so use the Rust call.
  - Maps without shapes draw territories as circles and adjacency as `Line2D`s, dashed between regions, as in the viewer.
  - Sea zones have no polygons in the map files, only `x, y`. Maps without shapes draw them as markers with names, with dashed coast links and sea lanes, as `seamap.js` does. Shape maps (Europe) give each sea its Voronoi cell (built 2026-12-01, `geometry.rs`), drawn under the land so only the water shows.
  - Labels are a `Label` at each anchor, hidden below a zoom threshold. Army counts are a small badge scene (`ArmyBadge.tscn`) per territory. Army pills and ship badges are pooled scenes.
  - A `Camera2D` gives pan and zoom (wheel, drag, pinch), with clamping that replaces `panzoom.js`.
- Cost: Europe is 61 territories and about 12.5k vertices. That's trivial for `Polygon2D` on GL Compatibility. Build once per map load, and change only colours and badge text per step.

## 3. Phase 1: port the viewer (replay)

| Viewer feature (file) | Godot equivalent | Effort |
|---|---|---|
| Load the log, URL params, file picker, drag and drop, gzip (`main.js`, `common.js`, `gzip.js`) | `FileDialog`, the window's `files_dropped` signal, command-line args (`-- --log path`). Gzip in Rust. | S |
| Run list (`#runs-list`, served from `runs/`) | A recent-files list, plus a folder browser of `runs/` | S |
| Replay state (`log.js`, `naval.js`, `armies.js`) | `ReplayLog` in Rust (above) | M (mostly Rust) |
| Map: shapes or nodes, owner fills, army counts, tooltips (`map.js`, `shapes.js`) | `MapBuilder.gd`, a tooltip `PanelContainer` on hover | M |
| Pan and zoom (`panzoom.js`) | `Camera2D` with a small script | S |
| Sea zones, coast links, ship badges with cargo (`seamap.js`) | Marker and badge scenes, `Line2D` lanes | S–M |
| Army badges `⚔12: 8i 2c 2a` (`armylayer.js`) | A pill scene per territory | S |
| Turn trail: attack and march arrows, conquests, placements (`trail.js`) | The mark list comes from Rust. Arrows are a `Line2D` plus an arrowhead `Polygon2D`, and placements are "+3" labels. | M |
| Timeline: slider, step, play and pause, speed, turn jumps, keys (`timeline.js`) | `HSlider` plus buttons, a `Timer`, `_unhandled_input` keys | S |
| Turn summary and status line | `Label`s | S |
| Action log, virtualised, with filters (`panels.js`) | `ItemList`, or a `Tree` with filter toggles (both handle thousands of rows) | S–M |
| Decision panel: candidates, scores, plans (`panels.js`) | `Tree` or `RichTextLabel` with the JSON shown as an outline | S |
| Player and region legends | `VBoxContainer` rows | S |
| Chart: per-seat stats with a metric toggle (`chart.js`) | A custom `Control._draw()` line chart, about 150 lines | M |
| Attitudes panel (`attitudes.js`) | A table `GridContainer`, with label thresholds from Rust | S |
| Result banner, warnings panel | `PanelContainer`s | S |
| Light and dark themes (CSS variables) | One Godot `Theme` resource. Defer dark mode. | S |

S is up to half a day, M one to two days. Phase 1 total: about **1.5–2.5 weeks** part time, including the Rust bindings.

Drop or defer: dark theme; virtualising (not needed at these sizes); the in-browser `runs/` directory listing (use a native picker); exact SVG styling. **Keep the web viewer for analysis** (section 6), so Phase 1 needs to match it for playing back games, not for every analysis convenience.

## 4. Phase 2: play UI, including the Napoleonic rules

The interaction model is the web page's `controller.js`, a phase-to-clicks state machine. Port it to one GDScript `PlayController` driven only by the prompt. Each item below needs its prompt fields in Rust first (they're shared with the web page if that ever resumes).

**New game and hot seat** (S–M)
- Map or scenario picker, from `MapData.list(maps/)` with thumbnails rendered from the polygons.
- Seats: 2–8, each human (with a name) or AI. The AI is a preset, or a free arena spec checked live (`ai::AgentSpec::parse` exposed as `validate_spec`).
- Difficulty and personalities (`attitudes.rs`, which already has the form fields), seed, and rules presets with a raw-JSON fallback (`parse_rules`).
- The Europe scenario: nation choice per seat, when phase 1 of Europe lands.
- The hot-seat cover, as in section 2.

**Classic** (M)
- Placement: click to place, a `SpinBox` count, shift-click places 1.
- Attack: a popover with 1–3 dice or blitz, the win odds and expected survivors from `OddsTable`.
- Occupy: an `HSlider` from min to max.
- Fortify: source, then target, then count.
- A card hand panel, with valid sets highlighted and a forced trade.
- Phase end buttons and `E`, `Esc` to cancel, `Enter` to confirm.

**Naval** (M, then S–M)
- Build in a highlighted sea. Select ships in a sea, cycling through them, then sail, load, unload or land, with the sea-battle and landing odds dialogs. Show moves left and cargo.
- **Ship groups with join and split** (Europe decision 6): the UI shows a group as one counter. Splitting opens a dialog of checkboxes per ship. A group move is sent as several per-ship `move_ship` actions until the engine has combined fleet moves (Europe phase 4). Then it becomes one action, and the UI hardly changes.

**Napoleonic** (from the queued list in plan.md)
- **Armies** (M): click an army pill to select it. Reachable and attackable territories light up (from the prompt's march list), and `march_army` follows. A `level_up` dialog offers a choice of skill (movement or supply) after a victory. The army sheet shows size, level, caps and skills.
- **Battle panel** (M–L): a docked panel while `phase == battle` or `join`.
  - Each round shows the dice rolled and the losses per side, from the `army_losses`, `pursuit` and `retreat` events. The dice are animated, but the result comes from the log line.
  - Odds of winning if you press on, from the typed odds.
  - **Press on / Retreat** buttons (`continue_battle`, `retreat_battle`), and the retreat destination when there is a choice.
  - **Joining**: in `join`, the armies that can join are listed with their sizes, with `join_battle` per army plus Done.
- **Unit types** (M):
  - `raise` dialog: cavalry and artillery per territory, with costs and the remaining pool.
  - Typed occupy and fortify: a single count slider applies the default mix (infantry first, as the agents do). An "Advanced" toggle shows per-type `SpinBox`es (i, c, a) sending `occupy_units` / `fortify_units`.
  - The mix appears everywhere a count does (`8i 2c 2a`).
- **Forage** (S–M): per-territory forage limits as a map overlay (toggle), and an attrition preview on march and fortify targets ("−2 attrition"). The preview is computed in Rust (`Prompt` adds `attrition_if` per target).
- **Typed odds** (S): `OddsTable` exposes the typed battle odds (`units.rs`), which the attack and march popovers use.
- **Rules help** (S): a `RichTextLabel` panel built from `docs/rules-napoleonic.md` and `docs/rules-naval.md`, trimmed, plus per-phase hints in the prompt bar ("Attack: pick a source with 2+ armies").

Phase 2 total: about **3–5 weeks** part time. The battle panel and ship groups are the largest items. The server-side rules and prompt work for the battle and join phases is needed whichever front end is chosen.

## 5. Milestones

Each milestone ends with something you can run and show.

| # | Deliverable | Effort | Main risks |
|---|---|---|---|
| M0 | `crates/godot` builds. A Godot 4.6 project at `godot/` loads it, and a button prints `MapData.load("maps/twin-seas.json")` stats. `play` session code split from HTTP. | 1–2 days | gdext 0.5 with Godot 4.6.x (pin `godot = "0.5"`, and set the API level to match the editor, using whatever feature flag 0.5 provides for this; check the gdext changelog). Workspace builds: keep `crates/godot` out of `cargo test --workspace`'s default members if its build is slow. |
| M1 | The map renders from JSON and shapes for every map in `maps/`, with pan and zoom, hover tooltips and labels. | 3–4 days | Rings with holes. Line widths when zoomed. |
| M2 | Replay: open a log (also `.gz`), with the timeline, owner colours, counts and the action log. Replay through the engine is checked against the sample logs. | 4–5 days | Old logs diverging, which needs the event-apply fallback. |
| M3 | Full viewer set: trail arrows, ships and seas, army badges, chart, decision and attitudes panels. | 1 week | Scope creep into analysis features. Stop at the table in section 3. |
| M4 | Classic play: new-game screen, a human against greedy and MCTS, paced AI playback, cards, hot seat with the cover. Logs go to `runs/human/` and replay in M2. | 1–1.5 weeks | Thread shutdown when a game is abandoned (reuse the `Abandoned` unwind). Catch panics at the FFI boundary. |
| M5 | Naval play, with ship groups shown as one counter (per-ship actions underneath). | 1 week | Ship selection UX on crowded seas. |
| M6 | Napoleonic play: armies, the battle panel, joining, unit types, forage overlay, typed odds, rules help. Needs the Rust prompt work. | 2–3 weeks | Prompt design for battles. Merge order with the `difficulty` and `europe` branches, which touch the same play files. |
| M7 | Packaging: Linux and Windows exports, with the `.so`/`.dll` built by `cargo` (Windows by cross-compiling with `x86_64-pc-windows-gnu`, or `cargo-xwin`, or a CI runner). | 2–3 days | Cross-compile linking, and MSVC vs GNU toolchains. The Windows export templates are already installed. |
| M8 (optional) | Web build: Emscripten 3.1.74, nightly Rust, `-Zbuild-std`, gdext's `experimental-wasm` (plus `experimental-wasm-nothreads` for hosts without cross-origin isolation). Needs `std::time::Instant` replaced (`mcts.rs:537`, `web-time` or a cfg), `std::fs` behind cfg (`Map::load`, `eval_file`), maps bundled into the `.pck`, and logs downloaded rather than written. | 1–2 weeks | The toolchain is the riskiest part of the plan. The gdext team calls web setup "rather involved" and lists improving it as its top 2026 priority. Firefox support is weaker. No threads means MCTS blocks the frame, so the no-threads build must cap think time or yield. |

Other risks:
- **Performance on big maps** is low risk: 61 polygons, tens of badges. Keep per-step updates to colour and text changes, and never rebuild nodes per step. Replay checkpoints every 20–50 actions keep seeking instant on 5,000-action logs.
- **Art and theme scope** is the open-ended one. Timebox the prototype to flat colours, one font and simple badges. Any art pass (parchment map background, unit icons, period typography for Europe) is a separate, explicit milestone after M6.
- **gdext churn**: the API still breaks between minor versions (0.4 to 0.5). Keep the binding layer small and plain-data so an upgrade touches one crate.

Total to a playable Napoleonic prototype on desktop (M0–M7): roughly **8–12 weeks** part time. M0–M4, which replaces the current play page for classic games, is about **4 weeks**.

## 6. What happens to the web viewer and play page

- **Keep `viewer/` (the replay viewer) as the analysis tool.** It's zero-install, works from `python3 -m http.server`, shares well, has node tests, and reads arena output directly. Keep fixing bugs and adding analysis features there (decision traces, attitudes, charts). The Godot viewer covers watching games, not analysis.
- **Freeze `viewer/play.html` and `crates/play`'s HTTP server** at their current features (classic and naval). Keep them building and keep their tests passing, since they're a test bed for the shared `Session` and `Prompt` code. Add no Napoleonic UI there. The Napoleonic prompt fields still go into `Prompt` in Rust, so the frozen page could pick them up later if Godot stalls.
- Revisit after M6: if Godot covers play fully, delete `play.html` and its browser tests, keeping the HTTP API only if a remote client is wanted.

## 7. Open questions for you

1. **Platforms:** Linux only for now, or Windows from the start (which decides when M7 happens)? macOS at all (that needs a Mac for signing)?
2. **Does a web build matter?** If yes, how soon, and is it acceptable for it to be single-threaded with capped AI think time? If no, M8 is dropped and the WASM cleanups wait.
3. **2D style:** flat "board game" colours (cheap), or a period map look for Europe (a parchment background, engraved fonts, unit icons)? Does anyone besides you do art?
4. **GDScript or C# for the UI?** GDScript assumed (it matches your other projects and needs no .NET).
5. **Replay of old logs:** is it fine for the Godot viewer to replay only logs from the current engine version (re-simulating), leaving older logs to the web viewer? That saves porting `applyEvent`.
6. **Where the Godot project lives:** `godot/` in this repo (assumed, so the crates and the UI change together), or its own repo with this one as a git dependency?
7. **Hot seat details:** should AI moves made between two human turns play behind the cover, or after the next player presses Start?
8. **Ship groups:** wait for the engine's combined fleet battles (Europe phase 4) before building the group UI, or build the UI first with per-ship moves underneath?
9. **Godot version:** stay on 4.6.x (installed, gdext-supported), or plan for 4.7 when it's stable?
10. **Freeze the play page now,** including dropping the queued Napoleonic web UI, or finish part 1 of the queued web work first as a fallback?

## User decisions (2026-11-28)

1. **Platform:** Linux first.
2. **Web build:** wanted, but later. Not in the first milestones.
3. **Style:** keep it simple for now (flat board-game colours).
4. **UI language:** GDScript for the UI.
5. **Replays:** the Godot viewer only needs to replay logs from the current engine; older logs stay with the web viewer.
6. **Location:** the Godot project lives in this repo (`godot/`, with `crates/godot`).
7. **Hot seat:** after a human ends their turn, AI moves are not shown yet. A second "Start <name>'s turn" screen lets the next human return to the screen first; then the AI moves since that human's last turn play back, then their turn starts. If two humans play back to back, the Start screen is purely a guard against hidden information.
8. **Ship groups:** design for groups now (join/split, shared movement), with per-ship moves underneath until combined fleet battles arrive in Europe phase 4.
9. **Godot version:** stay on stable releases with long support, no betas. Godot has no formal LTS for 4.x, so this means the current stable 4.6 line (4.6.3) until 4.7 is stable and has had maintenance releases.
10. **Web play page:** frozen at its current features (classic and naval). The queued Napoleonic web UI is dropped in favour of Godot.

## Keeping network multiplayer possible (far future)

Nothing planned blocks it, provided play keeps one seam: **the UI talks to a session interface (prompt in, action out, redacted events back), never to the full game state.** In-process (gdext) and remote (a server) sessions then look the same to the UI. Rules to keep:
- **The server is authoritative.** Rules, dice and AI seats run in the Rust session; a network client only sends actions and draws what it's sent. The `play` crate already works this way over HTTP.
- **Redaction per seat** already exists (hidden cards). Every event a client sees must come through it.
- **Never send the RNG seed to a player's client.** Re-simulating a log with the seed (the plan's replay method) is fine for the viewer and for finished games. A live client given the seed could predict dice and card draws, so live play must apply received events rather than re-simulate.
- **Logs make reconnect and resume possible:** a session can be rebuilt from its log, as tournament `--resume` already does.
- **Decisions by players other than the current one** (the defender choosing joins, future mercenary bids) need a prompt addressed to that seat. The engine assumes the current player decides everything today; that's a known gap for local play too, not a network blocker.
- Hot-seat covers don't apply to networked seats; turn timers and async play would be new session features.

### Playtest quick wins (branch `godot`, 2026-11-29)

The client-side items of the Napoleonic playtest (full list and limits in `progress.md`):
battle modal with rounds, joins and a result; menu with save / load (log copy + seeded fork)
and surrender (`GameSession.start_watch`: fork with every seat an AI); drag to move; end
button bottom right with phase labels and a light confirm; points label; forage glow; spent
counters dimmed with a message; VP stars; income overlay; larger army counters; strength bars
for armies and navies; score table restyle; rules as BBCode; log follows and shows rounds
(`describe.rs`: "Round N"); minors not counted as players; a preset picks the Europe map; a
project-wide theme (`godot/theme/main_theme.tres` from `godot/tools/make_theme.gd`).

Join report: the engine was right (`play::prompt::tests::offered_joins_commit_the_army`); the
UI showed nothing. Joins now read "X marches to the guns from Y (+N)", draw a dashed `join`
trail mark (`viewer.rs`) and are listed in the battle modal.

Skipped as rule changes: undo before the first attack, garrison/army transfers, garrisons
moving 1, a single move-and-attack phase, provinces at zero.

### Phase 4 merge and playtest 2 (branch `godot`, 2026-12-01)

**Merge.** `master` (phase 4: naval play under the Napoleonic rules, the treasury) merged into
`godot`. Conflicts: `crates/play/src/prompt.rs` (both kept: the Napoleonic fields and phase 4's
`more` action list) and `progress.md` (master's snapshot, then the godot progress).

**Phase 4 in the play UI.** The prompt grew (Rust, `play::prompt`): `groups` (each ship group
with its `move_group` / `unload_group` targets, battle and landing odds; single ships too),
`ShipInfo.group / marshal / units`, typed landing odds as an army battle with the armies that
would join (`GameState::preview_landing`), `MarchInfo.embark` (groups an army may board),
`BattleInfo.landing` (no retreat), `treasury`. The UI uses the engine's groups instead of its
own: select a sea, pick a group, merge groups or split ships off (free), sail the group
(`move_group`), unload or land it (`unload_group`); an army embarks from its sheet or by
clicking a green sea; a landing is fought in the battle modal; "Bank the rest" ends placement.
The replay board follows `ship_grouped` and the marshal aboard each ship; trail marks cover
`landing_started` / `landing_ended` and `embarked`. AI Britain lands armies in play
(`play_check.gd`, all-AI game).

**Playtest 2 (client side).** Sea cells (Voronoi of the sea points over the map, the land
drawn on top; hints only for links the cells don't show; clicks on water pick the cell);
level-up window; battle modal rebuilt (`battle_view.gd`: fixed layout, rounds count up with a
pop and flash, totals count down), other seats' battles played back in it with a skip and a
"Show AI battles" switch; separate tooltips for counters and provinces; army tags with full
names side by side; armies at sea as tags next to their fleet; MCTS 0.3 s as the new-game
default; player rules (`docs/rules-play.md`) in the rules window; fought battles fold into one
log line; parchment texture (noise, multiplied over the fills); ship trails chained per group
and faded faster, a seat's run of ship moves played back as one step; income and forage
layers as gradients with a legend; the result says rounds.

### Balance-round merge (branch `godot`, 2026-12-02)

**Merge.** `master` at 30b778b (the balance round: fortresses, scaled province income,
treaties, every phase 5b option in the preset) merged into `godot` without conflicts. The
prompt tests then failed on two prompt bugs the new preset exposed, fixed in `play::prompt`:
garrison attack targets included provinces of a power at peace (treaties), and single-ship
moves were offered for an army's transports (which move only as a group).

**The new rules in play and replay.**
- Replay (`crates/godot`): the header has `fortresses` (with each one's home seat),
  `treaties` (named from the map's scenario; logs carry only the pairs), `income_scale`,
  `home_points`, `province_points`, `home_of`; boards have `income_carry` (from
  `turn_end.income_carry`) and `points` per seat (checked against the engine's
  `province_points` and `income_carry` in `balance_round_fields`). The first line of the round
  after a treaty's last says "⚖ Treaty ended: the Peace of Basel (France–Prussia)". Log text
  for subsidies, appeasing, banking, reforms by kind (decay, after defeat with militia),
  uprisings, liberation, reform unlocked, unrest from 3, ship groups (sail, group, split,
  unload), embarking, and landing totals (one "lost, killed" for all rounds).
- Prompt: `MarchOdds.walls` and `BattleInfo.walls` (walls still standing; they are part of
  the defenders, so the odds already include them; the prompt test checks both).
- GDScript (`scenario_info.gd`, shared by play and replay): a tower by fortress counters with
  the wall count (grey when home-only walls are held by another nation); the province tooltip
  says who the walls count for; "Walls (Magdeburg)" rows and a fortress icon in the battle
  modal, "incl. N walls" in march odds; the treaties in force under the score table; a click
  on a protected province says "At peace with Prussia through round 6: the Peace of Basel…";
  "Provinces: 50 pts + 3 carried = 53 → 10 (5 pts each), 3 carried to next turn" under the
  points; the income layer (I) and tooltips use province points with the home bonus.
- `docs/rules-play.md`: fortresses, province points and carry, treaties, subsidies,
  uprisings, decay, reform after defeat.

**Playtest 2 notes.** The winner window is centred on the map view (left of the side panel)
and says the rounds. Ship pills draw the anchor and sail in the owner's colour on parchment
(the emoji sails were red for everyone). Infantry, cavalry, artillery and fortress icons
(`godot/icons/*.svg`, `unit_icons.gd`) in the army sheet, the raise buttons and the battle
modal's side composition.

**Checks.** A Europe preset fixture (`europe-preset`, short game) joins the replay fixtures;
`play_check.gd` plays a full Europe preset game with France and Britain human (hot seat)
against greedy AIs and checks the fortress marks and tooltip, the treaty panel, a treaty
refusal, the income line, the points layer, a treaty's end in the log and subsidy text.


### Diplomacy round merge and the diplomacy screen (branch `godot`, 2026-12-02)

**Merge.** `master` at 97d9014 (the diplomacy round) merged into `godot` (8bc1219). Conflicts:
`crates/play/src/prompt.rs` (both kept: the Napoleonic, group and treasury fields next to the
`seat` / `current` / `diplomacy` fields; the treaty attack-target fix was identical) and
`crates/godot/src/describe.rs` (the godot `body()` refactor with master's sentences for offer,
respond, break_treaty and march_through; the passive-unrest extra moved before the generic
unrest one, which shadowed it). Drivers: `arena::play_match` (run by `play`'s session for every
seat, human or AI) already asks `actor()`; the prompt tests now prompt `actor()`; the play
scene keys on `prompt.seat`, so a human responder gets the prompt. All checks passed; `godot`
was then merged into master (e24c976, `--no-ff`) and the checks passed there too.

**Diplomacy in the play scene** (`godot/scripts/diplomacy_view.gd`, `play.gd`):
- Prompt: `diplomacy.powers` (each other living major: `toward_you` / `from_you` by
  `ai::util::friendliness` without attitudes, `betrayals`, `unrest`). Everything else comes
  from master's `diplomacy` block (offers with deals and limits, breakable with the cost,
  subsidy room and targets, access, marches through, the offer to answer).
- Diplomacy screen (D, or the top-bar button in scenario games): a table of the majors
  (friendliness word and number with a tooltip on how AIs judge offers, treaties with rounds
  left and names, unrest) and per power Propose / Subsidy / Break, each opening an editor under
  the table (offer: deal, rounds, payment, a sentence of what it means; subsidy: amount; break:
  the cost from `breakable` and "Break the treaty" / "Keep it"). Read-only outside the human's
  turn (the last block seen).
- Offer modal (`respond` phase): "Austria is asked" / "Austria: France offers you peace (no
  attacks) for 5 rounds (through round 6) + 3 points", what the deal means, the payment,
  friendliness both ways, current treaties; Accept / Reject. Hot seat: the cover says "Pass to
  Austria" (button "I am Austria: show the offer"), and after the answer "Back to France".
- Treaties on the replay board (`Board.treaties`, `state.treaties` with the kind): starting
  ones, accepted offers added, broken ones removed; the treaty panel (play and replay) and the
  refusal text use them. Tested against the engine's treaties at every position of a
  diplomacy log.
- March through: `_through(marshal)` from `diplomacy.marches_through`, ringed with the army's
  plain targets (a plain march wins when both reach a province), a click marches (own land) or
  asks to confirm (attack); access land gets a dashed ring (`badge_layer.access`).
- Fix: `play::session::parse_rules` now knows rules fields serialised only when not default
  (`region_bonuses`), so forks of Europe preset logs work (Retry, Load, Surrender).

**Checks** (`play_check.gd`, section 3i; `PLAY_ONLY=diplomacy` runs it alone): a human France
offers an AI peace with a payment (answer logged, treaty panel when accepted), pays a subsidy,
breaks the Peace of Basel (cost text, Keep, confirm, log, panel); hot seat France → human
Austria (covers both ways, the modal's names, the new treaty); an AI's access offer to a
human and a march through, both forked from a fixture log (`fixtures::march_through_game`:
Austria offers Prussia access and levels up movement until a march through reaches a province
no plain march does; written by `replay_fixtures` as `march-through.jsonl`).

### Master merge (standing access) and playtest 3 (branch `godot`, 2026-12-05)

**Merge.** `master` d038970 (second diplomacy round: standing access, hopeful offers, MCTS
naval filter; play prompt garrison fix) merged into `godot` (c92f392). Conflicts:
`crates/play/src/prompt.rs` (the screen's `powers` next to master's `stays` / `guests` /
`hosted`) and progress.md. The `parse_rules` fix survived. Stay targets in `marches[].to` are
now friendly with `stay: true` (they read as attacks before). Guests show as tags in their own
colour with a "guest" mark in the host's land; stay targets ring blue.

**Engine (optional log field):** `battle.phases` for army battle rounds with unit types (dice,
hits and losses per phase and firing type; docs/log-format.md). Same dice stream, identical
games; old logs default to no phases.

**GameSession:** a shadow `GameState` kept from the session lines (seed private to Rust):
`diplomacy_for(seat)` and `forage_now()`.

**Playtest 3 UI:** dice tray in the battle modal, level-up chosen at once, income/supply layer
numbers with shrunken counters, attrition skulls, log filter, news stack (play and replay),
unit types in log and battle text, watch-mode fixes, replay side-panel layout and faction
table. Details in progress.md ("Playtest 3").

### Europe-only client and UI round 4 (branch `godot`, 2026-12-05)

From the user's "Next round decisions (2026-12-05)" in `plan.md`. `main` (preset4: infantry
attack 2, the marshal die, per-nation `difficulty` and `blurb`) merged in first (4009e5e, no
conflicts).

**Stripped (GDScript and scenes only):** the map browser (`main.gd` is now a main menu over the
Europe map: New game, Load game, Replays, Recent logs, Quit); the new-game screen's map and rules
pickers, custom specs and seat count (now: game length short / middle / total, "Play as", a row
per great power with Human or an AI preset, AI difficulty, seed); in `play.gd` cards (hand,
trades, the Cards column), setup placement, the classic placement spinner, dice-count and blitz
attacks (every Europe garrison attack is a battle), the naval-rules help fallback; the quick
start (`--play` takes `--nation`, `--humans`, `--ai`, `--length`, `--difficulty`, `--seed`); the
export copies only the Europe map and shapes, `docs/rules-play.md` and the Europe sample log;
the exported `--smoke` plays a 3-round Europe game. Checks for classic and naval-classic play
(the twin-seas games, classic naval ship groups, dice odds) are gone; the solo, hot-seat,
Napoleonic, quick-wins, retry and abandon checks now run on short Europe games.

**Kept, and why:** the Rust crates untouched (engine, ai, arena, play, viewer and their test
maps serve the AI lab; `crates/godot` is shared code: `options()` still lists every map,
`GameSession` accepts any request, the replay fixtures cover every ruleset). The replay viewer
still opens any log (its default is now the Europe sample), so `smoke.gd` still builds every map
through MapView and `replay_check.gd` is unchanged. Ship groups stay (phase 4 is in the preset).

**New shared helper:** `godot/scripts/europe.gd` (`Europe`): map, presets, lengths, the
nations from `options().maps[].scenarios[0].nation_info` (difficulty, label, blurb; plain names
when absent), requests.

**UI round 4:**
- Log show/hide: the top bar's log icon or `L`.
- Score table: simple (great powers only: VP, provinces, treasury) by default; "Full table"
  adds units, the minor powers and the AIs' personalities.
- Footer bar: a card per army of the player at the screen (name, level ★ with "+" for a level
  to choose, units by type with icons, marches left / movement, supply where it stands: forage
  minus units, or at sea); the tooltip has the details; a click centres and zooms the map
  (`MapCamera.focus`) and, in the attack phase, selects the army.
- Top bar: icon buttons (`godot/icons/ui-*.svg`) with the shortcut keys in their tooltips.
- Treasury: a coin and the balance at the right of the top bar (the prompt's on the player's
  turn, else tracked from `banked` / `turn_started` events), for the player at the screen
  (hot seat: the human to move or who moved last).
- Start screen: each nation's difficulty label (coloured) and blurb from the scenario data.

**Checks:** smoke (main menu, quick start, every map); play check: the new-game screen (7
nations, difficulty and blurb, tolerance of data without them, play as, hot seat, lengths,
seed) and `ui_round4_checks` (log toggle by button and key, simple and full tables, icon
tooltips, the treasury, army cards and the click that focuses and selects).
