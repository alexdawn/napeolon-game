# Progress (2026-12-05)

A snapshot of where the project stands. The detailed record is in `plan.md`, `docs/notes.md`, `docs/europe.md`, `docs/attitudes.md` and `docs/godot-plan.md`.

## On main (formerly master)

- **2026-12-05:** `godot` merged into main (playtest 3, diplomacy screen, the battles and rules3 UI); see the sections below.

All tests pass, as of the diplomacy2 merge (2026-12-03): the overflow-checked workspace, 78 viewer tests, and the Godot checks (240 + 213 + 107). Master now holds every branch: phase 4, balance, diplomacy, diplomacy2, and `godot` up to e24c976. Earlier list:
- the Rust workspace, with overflow checks (`CARGO_PROFILE_RELEASE_OVERFLOW_CHECKS=true cargo test --release --workspace`);
- 78 viewer tests (3 skipped);
- the `strategy-godot` crate tests (21) and the `play` tests;
- the Godot headless checks (`tools/godot_check.sh`: 240 replay + 213 + 102 play checks).

- **The Godot front end (branch `godot`: M3–M7, playtests 1 and 2, phase 4 and the balance round in the UI) is on master,** merged with the diplomacy round. In the merge: the prompt's treaty fix was the same on both sides; the drivers already act for `GameState::actor()` (the arena loop, which `play`'s session runs); the play scene answers an offer to a human (Accept / Reject).
- **Standard rules:** fixed cards. The standard analysis field is greedy, wolf and MCTS (P).
- **Greedy's new defaults:** `compact_weight=1, attack_threshold=0.7, trade_weight=1`. The old greedy is `greedy:compact_weight=0,attack_threshold=0.6`.
- **Difficulty:** Easy, Normal, Hard (unbiased) and Expert, with MCTS mercy at Easy (0.55) and Normal (0.9).
  - **Frozen until real human playtests:** no more calibration, and no learned-evaluation refit until the rules settle.
  - Homogeneous-field results are in `docs/attitudes.md`.
- **Europe 1805** (`--rules napoleonic-europe`, also `-short`, `-middle` and `-total`):
  - 7 majors, 8 minors, and rebel seats (20 seats);
  - victory cities, with middle length at 9 VP;
  - trade zones;
  - reforms with a 90% success roll;
  - dead marshals stay dead;
  - province income without region bonuses, and no cards;
  - minors turtle in fortress capitals.
  - **Phase 5b mechanics (`nations.*`):** uprisings and liberation, Spain's and Ottoman decay, reform after defeat, historical relations, subsidies (leader by VP). All in the preset since the balance round.
  - **Optional, off by default:** city-only recruiting at double cost outside home, and Britain's unrest.
- **Balance round (merged 2026-12-01):**
  - **New options, on in the preset:** fortresses (the Alps for any holder; Bohemia, Komárom, Magdeburg, Metz/Strasbourg and Lille for their home nation), scaled province income (every province pays something), and early treaties (no attacks between some pairs for 4–6 rounds).
  - **Scores (7 × greedy):** Fra .40, Bri .51, Aus .54, Pru .58, Rus .52, Spa .52, Ott .43. With attitudes and in the mixed field, a few nations sit just outside .35–.65 (France .34, Ottomans .33 in mixed).
  - **Costs:** the turn limit is reached in 32–46% of games; fewer minors survive; Britain is invaded in 28% of games.
  - **Open questions are in `plan.md`:** 8 VP for the middle length, Spain's near-permanent decay, breakable treaties.
- **Diplomacy round (merged 2026-12-02):**
  - **On in the preset:** general subsidies (any major to any major); Britain's unrest +1 when it does nothing against France; breakable treaties (unrest +3, and every major less friendly to the breaker); offers of peace or military access with an optional payment; marches through access partners.
  - **Trade treaties are built but off** (the Ottomans collapsed with them).
  - **How offers are answered:** an offer puts the game in a `respond` phase where the responder acts (`GameState::actor()`), so a human answers at once, also in hot seat.
  - **Scores:** France .50, Britain .42, Austria .54, Prussia .57, Russia .57, Spain .53, Ottomans .36 (7 greedy). The Ottomans are .31 in the mixed field.
  - **Cost:** longer games. 52% (7 greedy) and 73% (mixed field) reach round 30. The open questions are in `plan.md`.
- **Phase 4, naval play under the Napoleonic rules (merged 2026-11-29):**
  - typed cargo; marshals embark with their army;
  - ship groups that fight one combined fleet battle;
  - landings fought as army battles, with a garrison cap on unloading;
  - greedy plans marshal landings.
  - **Result:** Britain is invaded in 12–16 games per 100, attempted in about 25. Britain's score is unchanged (.72), France is up (.35 → .58), Russia down (.57 → .43). Balance now: France and the Ottomans high, Austria and Prussia low.
- **Treasury:** on in the preset. Unspent gold carries over, and there is a `bank` action. It barely changes balance so far.
- Phase 4's open questions are in `plan.md`: escorted embarking from a contested sea, MCTS and ship groups, wolf and hahn without ships.

- **Second diplomacy round (diplomacy2, merged 2026-12-03):**
  - **Long games aren't stalemates.** Conquest runs at about 8.5 territories a round all game. Peace offers pause about 30% of the borders between majors, and 9 of 16 VP is a high bar.
  - **Agent fixes:** neighbours at peace are no longer treated as threats or targets; MCTS only makes the naval moves greedy would (transports per seat 14.7 → 2.1, none lost at sea).
  - **Offers that may be refused:** AIs make them to other AIs only (about 0.4 refused a game). Human seats get only reasonable offers (`Agent::is_human`).
  - **Standing access (`nations.access_stay`, on):** armies may stay in access-partner land.
    - Guests defend first, and are sent home when access ends.
    - An army at or over the territory's forage limit, with no threat nearby, gives the guest +1 unrest. Over the limit, it also costs the host's friendliness 0.05.
  - **Scores:** France .54, Britain .39, Austria .55, Prussia .63, Russia .49, Spain .45, Ottomans .45 (7 greedy). The mixed field is between .36 and .63.
  - **Games still run long:** 44% of greedy games and 81% of mixed games reach round 30. MCTS idles late in the game, so Britain holds the Channel.
  - **Proposal:** `victory_vp: 8` (52% → 34% at the limit with greedy) or a longer limit with seasons. Open questions are in `plan.md` and `docs/notes.md`.
  - **Merge fix:** the play prompt's garrison targets now use the engine's `attack_blocked`, so guest armies under a treaty are respected.

## From branch `godot` (merged into main 2026-12-05): diplomacy screen, playtest 3

- **Diplomacy screen (D):** friendliness, treaties, access and unrest for each major; propose
  peace or access with a payment; subsidies; breaking a treaty (cost, confirmation). Offer
  window for the asked seat, with hot-seat covers. When not the human's turn, or after a
  surrender, the screen is rebuilt from the game now (`GameSession.diplomacy_for`).
- **Master (d038970) merged in** (c92f392): standing access, hopeful offers, MCTS naval filter,
  garrison-target fix. Conflicts in `crates/play/src/prompt.rs` (powers + stays/guests/hosted)
  and progress.md. **Shared-code fixes to review:** `play::napoleonic` lists stay targets as
  friendly marches with `stay: true` (they were shown as attacks with odds against the host);
  `play::session::parse_rules` accepts Europe preset headers (from before).
- **Guests in play:** a guest army's tag keeps its own colour with a pale-blue "guest" mark;
  tooltips name the host, the access deadline and overstay costs; stay targets are ringed blue
  with their cost; expulsion and overstay log lines.
- **Engine change to review (for the dice):** `battle` events of army battle rounds with unit
  types carry an optional `phases` list (per combat phase: dice and hits by firing type
  `[inf, cav, art, marshal]`, losses by type, wall hits). `units::fire_by_type` rolls the same
  dice as `ranged_hits` / `melee_hits` in the same order (test); games are identical before and
  after (two Europe seeds compared line by line). Old logs replay unchanged (field defaults to
  empty). **When merging the `battles` branch** (it adds `Combat` to `melee_hits`), update
  `fire_by_type` to match; the test `fire_by_type_matches_the_phase_hits` catches a drift.
- **Playtest 3 (all 9 items):** dice in the battle modal; level-up chosen at once; income and
  supply layers with big numbers; skulls on attrition; log filter; news stack (play and replay);
  unit types in the log and battle rounds; watch-mode fixes; replay layout and faction table.
  Details in "Playtest 3" below.
- **To try it:** in `../strategy-game-godot`, run `tools/godot_build.sh`, then `$GODOT --path godot -- --new-game`.

## Main (battles, rules3) merged into `godot`, with its play UI (2026-12-05)

- **Merge (62f3a58):** conflicts in `game.rs` (`fight_round_typed`) and `docs/rules-play.md`
  (both sides kept). `units::fire_by_type` now takes the battle's `Combat` (infantry attack
  values) and rolls the marshal die (`units.marshal_die`) after the side's units, as
  `melee_hits` does; the logged phase's marshal slot holds the die plus the level bonus dice.
  The test runs three `Combat`s. Games are identical to main's apart from `phases` (Europe
  seeds 3 and 7, with and without `marshal_die`, compared line by line).
- **Garrison battles:** a garrison attack has one button, "Attack: open the battle", with the
  typed odds (new `attack[].odds` in the prompt, from `preview_garrison_battle`); no dice
  count or blitz. The attack is followed like a march (battle modal, joins, rounds, result),
  AI garrison battles too.
- **Counter offers:** Counter… in the offer modal (deal, rounds, a payment to you; the same
  terms can't be sent); the proposer gets a counter modal ("X counters your offer with …",
  Accept / Reject, no counter to a counter), behind a "Back to X: show the counter" cover in
  hot seat. AI counters to a human use the same modal.
- **Access ends:** the `access_end` window: where leaving goes, the stay's p_win, unrest
  (and a revolt warning), the goodwill lost; Stay regardless… asks for confirmation. Hot-seat
  covers to the guest and back.
- **Levels:** the modal forces the choice when the level becomes usable, i.e. at the start of
  the owner's next turn (the engine's `earned` joins `pending` at the end of the turn, and only
  `pending` is offered). The army sheet shows a level won this turn and the victories still
  needed; the battle result says "X earns a level: choose it at the start of your next turn".
- **Rookies:** names follow `marshal_rookie` in play; the log reads "Hill returns as a rookie,
  in Moore's place (Britain)"; a news item "Hill returns as a rookie". Stuart comes from the
  scenario (checked in the header).
- **Checks:** `replay_fixtures` writes `forks.json` (greedy Europe positions: Britain may land
  an army; a guest's access ended; a proposer faces a counter). Phase 4 lands from the landing
  fork (embark, sail and bank still from the random game); the hot-seat game has a 14-round
  limit, so it always ends; new D6–D8 checks drive counters both ways and access end; the
  scripted human counters, leaves or stays, and opens garrison battles (choosing the garrison
  in the force chooser).

## Branch `godot`: Europe-only client and UI round 4 (2026-12-05, not merged)

- **Merged main** (fast-forward to ffb0c45, then preset4 at 4009e5e, clean).
- **Napoleonic Europe 1805 only** in the Godot client: main menu over the map (New game, Load
  game, Replays, Recent logs, Quit) instead of the map browser; the new-game screen offers game
  length (short / middle / total), "Play as", Human or AI preset per great power (hot seat),
  AI difficulty (default normal) and seed. Cards, setup placement, classic dice/blitz attacks
  and the map/rules pickers are gone from GDScript. Rust untouched (the AI lab and the replay
  viewer still use every map and ruleset; the viewer opens any log). Export: Europe map, rules
  and sample only. Tag `generic-engine-v1` = before.
- **UI round 4:** log show/hide (icon, `L`); simple/full score table; army footer bar (units by
  type, level, marches, supply; click to focus, zoom and select); icon top bar with keys in the
  tooltips; treasury always shown; nation difficulty label and blurb on the start screen (from
  preset4's scenario data, tolerated when absent).
- Details: `docs/godot-plan.md`, "Europe-only client and UI round 4". Shared helper
  `godot/scripts/europe.gd`.
- **To try it:** `tools/godot_build.sh`, then `$GODOT --path godot` (or `-- --new-game`).
- **Not done here (next round):** localisation, the map border/sea cleanup.
- **Checks (at 56e2af5):** `cargo test --release -p strategy-godot` 26 pass; `-p play` passes;
  `tools/godot_check.sh` 230 + 213 + 553; `node --test viewer/test/` 82 pass, 3 skipped; the
  overflow-checked workspace passes; `tools/godot_export.sh` self-test ok (Europe map, sample
  replay, a 3-round AI game).

## Next steps

1. **Playtest** the diplomacy screen, guests, playtest-3 UI and the rules-round-3 UI (counters, access end, garrison battles).
2. **Decide the game length:** `victory_vp` 8, or 40–45 rounds with seasons. Late-game MCTS idling is the next agent job.
3. **The rules design pass from playtest 1, closer to Shogun than Risk (in `plan.md`):**
   - undo until the first attack;
   - moving units between garrison and army;
   - garrisons moving 1;
   - one move-and-attack phase;
   - provinces allowed to drop to 0;
   - from playtest 2: level-ups after the turn and slower, garrison battles played like marshal battles.
4. **Seasons** (`plan.md`): quarterly rounds, per-territory winter, harsh winters and late springs, and "Spring 1806" on screen.
5. **Balance follow-ups** after the rules pass and seasons: a light retune, and the open questions above.
6. **Godot follow-ups:**
   - Windows export.
   - Animations: movement tweens (dice done).
   - A defender prompt for retreat and join choices, which needs engine support.
   - Unit-type odds for garrison attacks.
7. **Later:**
   - Random events instead of cards.
   - Diplomacy and annexation penalties for minors.
   - Mercenaries.
   - Network multiplayer and WEGO (both kept possible by the design).

---

# Branch `godot`: Godot prototype progress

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

## Phase 4 merge and playtest 2 (done, 2026-12-01)

**Merge of `master` (phase 4 + treasury) into `godot`** (merge commit 070126f). Two conflicts:
`crates/play/src/prompt.rs` (kept both sides: the Napoleonic `nap` fields and phase 4's `more`
action list, both in `all_actions`), and `progress.md` (add/add: master's project snapshot
first, then this file's godot progress). Everything else merged cleanly, including master's
Godot replay reader changes for the 8 new events. All checks passed after the merge, before
any new work.

**Phase 4 for a human (play UI).**
- Prompt (Rust): `groups` (every ship group, single ships too, with whole-group sail and
  landing targets checked by the engine, fleet-battle odds for the group's fleets, typed landing
  odds as an army battle with the armies that would join), `ShipInfo.group/marshal/units`,
  `MarchInfo.embark`, `BattleInfo.landing` (no retreat), `treasury`. Test
  `phase4_group_fields_match_rules` (random Europe games preferring naval actions: group targets
  legal, every group action covered, embarks listed, landings seen as battles with no retreat).
- UI: the client-side ship groups are replaced by the engine's: select a sea, pick one of its
  groups (buttons), "Merge in" / "Merge all groups here" (`join_group`), "Split" per ship
  (`split_ship`), click a ringed sea to sail (`move_group`), a coast to unload or land
  (`unload_group`); loading stays per transport (`load`, infantry first). An army embarks from
  its sheet ("⛵ Embark in …", room shown) or by clicking a green-ringed sea. Landings show in
  the battle modal ("Landing at X", the landing party, joins from land, no retreat). "Bank the
  rest (N) →" in placement; "Includes N from the treasury" under the points.
- Replay board: ships keep their group and the marshal aboard (`ship_grouped`, `embarked`,
  `army_landed`, `landing_started`, `marshal_lost_at_sea`); trail marks for `landing_started` /
  `landing_ended` (a landing arrow with losses and ✓/✗) and `embarked` (a load arrow).
- **AI landings in play:** the session runs master's agents, so greedy Britain now lands armies
  (play_check: an all-AI Europe game sees landings by Britain; arena seed 3 has 23 landings,
  most by Britain). The user's "GB does no naval invasion" was the branch predating phase 4.

**Playtest 2, client side: all 15 done.**
1. Sea zones as polygons: each sea's Voronoi cell over the map (`geometry.rs`
   `voronoi_cells`), drawn under the land so only the water shows, in alternating blues with
   faint edges; graph edges for seas are gone; dashed hints only where cells don't show a link
   (Europe: 3 sea links, 3 coasts); a click on water picks its sea (`sea_cell_at`), as does a
   click on a ship pill; selected / target seas are tinted and outlined.
2. Level-up window ("Promotion!"): per marshal, +Movement (1 → 2 marches) or +Supply (train
   +4 → +6), or "Decide later" (the side-panel buttons stay for the turn).
3. Battle modal rebuilt (`battle_view.gd`): fixed title, subtitle, odds line, two fixed-width
   side columns (4 rows, then "+N more"), a fixed-height rounds table with fixed columns, totals,
   a note line and the buttons; nothing moves between rounds.
4. New rounds animate: the numbers fade in, pop and count up, one round after another; the side
   totals count down with a red flash.
5. Separate tooltips: the counter (badge: units by type, in armies / garrison; army tag:
   marshal, units by type, movement, supply, wins, spent) and the province (owner, region,
   units, VP, income, forage, coasts).
6./7. Army tags under the badge with the full name and size ("Masséna ⚔12"), several side by
   side; spent ones darkened.
8. New-game default AI: "MCTS (0.3 s)" (`mcts:time_ms=300`) is first in the presets.
9. Armies at sea: their tag ("Ney ⚔9") right of their fleet's pill; the sea tooltip lists them.
10. Rules window: `docs/rules-play.md`, a short player's guide (goal, a turn, armies and
   garrisons, combat table, battles, joining, retreat, marshals, forage, ships, nations, keys);
   classic and naval games still show `rules-naval.md`. Exported builds copy it.
11. Log: once a battle is fought, its lines (march, joins, rounds) fold into one line
   ("▸ ⚔ Victory: X taken · 3 rounds, losses 4 / 6"); clicking it unfolds them.
12. Other seats' battles (and landings) play back in the battle modal, paced with the playback
   speed (rounds animate, the result stays a moment, then it closes); "Continue", "Skip to my
   turn" and a "Show AI battles" switch; off at Instant speed and when skipping. Human
   defenders see "X held" / "X lost to Y".
13. Parchment: a tileable noise texture multiplied over the fills and the sea (shape maps).
14. Ship trails: a seat's ship moves that continue each other draw as one dashed path with one
   arrowhead; past ship marks fade twice as fast; in playback a seat's run of ship moves (sail,
   group, load, build) shows as one step.
15. Income (I) and forage (G) layers colour provinces on a gradient (income cream → brown,
   forage red → green), with a legend bottom left; one layer at a time.

Also: the result banner says rounds, not turns.

Not done (engine rule changes, by instruction): level-ups after the turn, slower level-ups,
garrison battles like marshal battles, and the playtest-1 rule items.

Limits: battle sides in watch mode come from the board before the battle (rows show starting
strength; totals follow the rounds); defender joins are named by marshal only. The sea cells are
plain Voronoi cells, so a sea's water can reach round a headland it doesn't touch in the map
(the hints cover the links that matter).

Try the screenshots: `$GODOT --path godot -s res://tools/play_shots.gd -- OUT_DIR [SEAT]`.

## Balance-round merge (done, 2026-12-02)

`master` (30b778b) merged without conflicts. Two prompt bugs it exposed are fixed in
`play::prompt` (treaty partners offered as attack targets; single-ship moves for an army's
transports). Shown now (details in `docs/godot-plan.md`, "Balance-round merge"):
- **Fortresses:** a tower right of the counter with the wall count, grey while home-only walls
  are held by another nation; the province tooltip names the fortress and who its walls count
  for (the Alps: anyone; the rest: the home nation). Battle modal: a "Walls (Magdeburg)" row
  with a fortress icon, the walls standing (`BattleInfo.walls`) apart from the real units; march
  odds say "incl. N walls" (`MarchOdds.walls`; the odds already counted them).
- **Treaties:** listed under the score table (play and replay) with their last round; a click
  (or drag, or landing) on a protected province says "At peace with Prussia through round 6:
  the Peace of Basel (France–Prussia). No attack, march or landing…"; the round after a
  treaty's last starts with "⚖ Treaty ended: …" in the log.
- **Scaled income:** under the points, "Provinces: 50 pts + 3 carried = 53 → 10 (5 pts each), 3
  carried to next turn"; the income layer (I) and the tooltips show province points with the
  home bonus.
- **Log text:** subsidies, appeasing, banking, reforms by kind (decay; after defeat, with
  militia), reform unlocked, uprisings (taken / put down), liberation, unrest from 3, ship
  groups, embarking, landings with one loss total.
- **Playtest 2 notes:** the winner window is centred on the map view and says the rounds;
  ship pills draw the anchor and sail in the owner's colour on parchment; infantry, cavalry,
  artillery and fortress icons (`godot/icons/`) in the army sheet, the raise buttons and the
  battle modal.
- `docs/rules-play.md`: fortresses, points and carry, treaties, subsidies, uprisings, decay,
  reform after defeat.

## Playtest 3 (done, 2026-12-05)

From `godot-play-test.md` ("playtest 3"). Commits after the merge c92f392: cccb5a5 (engine
phases, guests), then the playtest commits up to the final one.
1. **Dice** (`godot/scripts/dice_tray.gd`, in the battle modal): the newest round's phases
   (opening salvo, ranged, melee) one after another; two rows of dice coloured by unit type
   (marshal bonus dice purple) tumble, settle, hits flash a starburst and break into fragments
   that fly to the other side's casualties (shown in casualty order, walls last). 0.3–0.7 s a
   phase from the playback speed; "Skip ▸▸" and the modal's skip finish at once. Counts are the
   engine's (`battle.phases`); faces are drawn consistent with the rules (not logged: the dice
   stream rolls counts). Rounds without phases (old logs, garrison skirmishes) get dice drawn
   from the losses, labelled so.
2. **Level-up window:** no "Decide later"; it stays until chosen ("The choice is made now").
3. **Layers:** Income (I) and Supply (G, was Forage) put the layer's number large in a pill
   on each province and shrink the counters. Supply = forage (trains included) minus units:
   "+3" green, "−2" red, on a fixed −6..+6 scale. Forage comes from `GameSession.forage_now()`
   (a shadow engine state kept from the lines; the seed stays in Rust), so it is fresh during
   AI turns and watching.
4. **Skull and crossbones** beside counters taking attrition (with the red glow); every seat's
   when watching.
5. **Log filter:** All · Battles (marshal vs marshal) · Territory · Marshals (killed/captured) ·
   Defeats · Diplomacy (offers, treaties, guests). Default: all categories but not "All", so
   placements, moves and subsidies are hidden. Folded battle summaries keep their categories.
6. **News stack** (`godot/scripts/news_stack.gd`): faction defeated, new rebel faction (a revolt
   or uprising by a seat not alive before), treaty signed / broken, reform, a victory city taken
   from a major. Cards at the map's left edge (newest on top, 6 shown); click: the dispatch
   (period text); right-click or Dismiss: gone. Replay: every line fed when a log opens, shown
   up to the position.
7. **Unit types in text:** "France places 1 infantry in Lombardy", "lost 2 infantry, 1 cavalry;
   killed 3 infantry", typed attrition; battle round cells "2 infantry, 1 cavalry".
8. **Watch mode:** diplomacy rebuilt from the game now (current friendliness, only living
   powers; "X is out of the game" if the seat fell); no "Skip to my turn" (top bar, modal, S);
   AI battles show Continue only. Audited: level-up, offer and cover modals need a prompt so
   never show when watching; the menu already disabled Save/Surrender.
9. **Replay:** the side panel now ends where the bottom bar really starts (its rows were taller
   than `BOTTOM_H`, hiding the chart); the players table scrolls past 300 px; eliminated
   factions (and rebels not risen) leave the table. In play they leave too (an eliminated human
   stays, greyed).

Checks: `play_check.gd` `playtest3_checks` (`PLAY_ONLY=playtest3` runs it alone; ~50 checks:
dice counts/faces/targets/skip, guest markers, news kinds/dismiss/upto, log categories, a Europe
game with AI battle dice, layers, level-up window, filter counts, news vs a reference, surrender
watch mode, replay layout at 1600×900, table rows, news by position). Rust:
`fire_by_type_matches_the_phase_hits`, `army_battle_rounds_log_their_phases` (engine),
`texts_name_unit_types`, `diplomacy_for_matches_the_prompt` (strategy-godot), the stay-march
assertion in `diplomacy_prompt_names_the_responder` (play). Screenshots:
`godot/tools/play_shots.gd` (now with dice and news), `godot/tools/replay_shot.gd`.

Not done here: the level-up-after-the-turn rule (branch `rules3`); the Masséna idle note (agent).
Limits: forage from `forage_now` is as of the lines received, so during paced playback it can be
a few lines ahead of the board shown; the log filter is in play only (the replay log is the seek
index).

## Next steps

- Windows export: `rustup target add x86_64-pc-windows-gnu`, mingw-w64, a `windows.*` line in
  `strategy.gdextension`, a Windows preset.
- Animation tweens; dice animation in the battle panel; defender prompts (engine gap).

## Check status (2026-12-05, master merge + playtest 3, code at 21f85e0+checks fix)

- `cargo test --release -p strategy-godot`: 25 pass (new: `texts_name_unit_types`,
  `diplomacy_for_matches_the_prompt`).
- `cargo test --release -p play`: all pass (stay marches checked in the diplomacy prompt test).
- `tools/godot_check.sh`: 240 + 213 + 202 checks pass (the play check now includes
  `playtest3_checks`; its count varies a little with the games).
- `node --test viewer/test/`: 78 pass, 3 skipped.
- `CARGO_PROFILE_RELEASE_OVERFLOW_CHECKS=true cargo test --release --workspace`: passes (new
  engine tests `fire_by_type_matches_the_phase_hits`, `army_battle_rounds_log_their_phases`).

## Check status (2026-12-03, the diplomacy screen, at a23f6a7)

- `cargo test --release -p strategy-godot`: 22 pass (new: board treaties against the engine in
  `diplomacy_log_replays`, `march_through_game_found`).
- `cargo test --release -p play`: all pass (new: `diplomacy.powers`, `parse_rules` on a preset's
  full rules).
- `tools/godot_check.sh`: 240 + 213 + 157 checks pass (new: the diplomacy section, 55 checks).
  On master after the godot merge (e24c976): 240 + 213 + 102.
- `node --test viewer/test/`: 78 pass, 3 skipped.
- `CARGO_PROFILE_RELEASE_OVERFLOW_CHECKS=true cargo test --release --workspace`: passes (also on
  master at e24c976).

## Check status (2026-12-02, after the balance-round merge)

- `cargo test --release -p strategy-godot`: 20 pass (new: `balance_round_fields`; the Europe
  preset fixture in `fresh_games_match_the_engine`).
- `cargo test --release -p play`: all pass (fixed: treaty attack targets, army transports'
  single-ship moves; new: walls in march odds and battles).
- `tools/godot_check.sh` (at 5cde5e6): 240 + 213 + 103 checks pass (new: the Europe preset
  fixture; result window centred with rounds; a full Europe game, France and Britain human in
  hot seat against greedy, with fortress, treaty, income-line and points-layer checks). The
  play check now takes about 6 minutes; its timeout is 1200 s.
- `node --test viewer/test/`: 78 pass, 3 skipped.
- `CARGO_PROFILE_RELEASE_OVERFLOW_CHECKS=true cargo test --release --workspace`: passes.

## Check status (2026-12-01, after the phase 4 merge and playtest 2)

- `cargo test --release -p strategy-godot`: 19 pass (new: Voronoi cells, Europe sea cells).
- `cargo test --release -p play`: all pass (new: `phase4_group_fields_match_rules`).
- `tools/godot_check.sh`: 240 + 187 + 86 checks pass (new: sea cells and sea picking; group
  merge then `move_group`; phase 4 as Britain: bank, embark, land; AI Britain lands in play).
- `node --test viewer/test/`: 78 pass, 3 skipped.
- `CARGO_PROFILE_RELEASE_OVERFLOW_CHECKS=true cargo test --release --workspace`: passes.

## Check status (2026-11-28)

- `tools/godot_check.sh`: 238 + 187 + 60 checks pass.
- `cargo test -p strategy-godot`: 17 pass. `cargo test --release -p play`: all pass.
- `CARGO_PROFILE_RELEASE_OVERFLOW_CHECKS=true cargo test --release --workspace`: passes.
- `tools/godot_export.sh`: exported build passes its `--smoke` self-test.
