# Progress (2026-11-29)

A snapshot of where the project stands. The detailed record is in `plan.md`, `docs/notes.md`, `docs/europe.md`, `docs/attitudes.md` and `docs/godot-plan.md`.

## On master

All tests pass, as of the phase 4 merge (2026-11-29):
- the Rust workspace, with overflow checks (`CARGO_PROFILE_RELEASE_OVERFLOW_CHECKS=true cargo test --release --workspace`);
- 78 viewer tests;
- the `strategy-godot` crate tests;
- the Godot headless checks (142 replay checks).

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
  - **Phase 5b mechanics, as `nations.*` options, off by default:** generic uprisings and liberation, unrest, Spain's decay, reform after defeat, historical relationships, British subsidies.
  - **Optional, off by default:** city-only recruiting at double cost outside home, and Britain's unrest.
- **Balance** (7 × greedy, preset): Fra .35, Bri .72, Aus .09, Pru .24, Rus .55, Spa .75, Ott .80. Austria is the main problem. The phase 5b numbers and open questions are in `plan.md` ("Phase 5b results").
- **Phase 4, naval play under the Napoleonic rules (merged 2026-11-29):**
  - typed cargo; marshals embark with their army;
  - ship groups that fight one combined fleet battle;
  - landings fought as army battles, with a garrison cap on unloading;
  - greedy plans marshal landings.
  - **Result:** Britain is invaded in 12–16 games per 100, attempted in about 25. Britain's score is unchanged (.72), France is up (.35 → .58), Russia down (.57 → .43). Balance now: France and the Ottomans high, Austria and Prussia low.
- **Treasury:** on in the preset. Unspent gold carries over, and there is a `bank` action. It barely changes balance so far.
- Phase 4's open questions are in `plan.md`: escorted embarking from a contested sea, MCTS and ship groups, wolf and hahn without ships.
- **The Godot replay viewer (M2) is on master.**

## On branch `godot`, not merged

21 commits; it branches from master before phase 4, so it needs a merge (expect conflicts in the Godot replay reader). Worktree: `../strategy-game-godot`. See its `progress.md` for details.
- **M3:** the full viewer: trails, ships, army counters, and the decision, chart and attitudes tabs.
- **M4:** classic play: new-game screen, human against greedy or MCTS, paced AI playback, hot seat with a cover screen, logs in `runs/human/`.
- **M5:** naval play, with ship groups that split and join.
- **M6:** Napoleonic play, including Europe 1805: army marches, battle panel, unit types, forage overlay, rules help, reforms, unrest, subsidies, VP.
- **M7:** Linux export (`tools/godot_export.sh`). Windows needs the `x86_64-pc-windows-gnu` target and MinGW.
- **"Retry from here"** in the viewer works: it replays the log with the same seed up to that position, then hands you the chosen seat.
- **A shared-code change to review:** `crates/play` now accepts the Napoleonic rules sections and all of a scenario's seats. The frozen web page still refuses the Napoleonic rules.
- **Playtest 1 quick wins (2026-11-29), all 19 from `godot-play-test.md`:**
  - a battle window over the map, with coloured losses and kills;
  - "Menu (M)": save, load, surrender (an AI takes your seat and you watch), and "Are you sure?" if unsaved;
  - a dark navy and parchment theme;
  - click-and-drag moves;
  - a red glow for armies over the forage limit; VP stars; an income layer (I);
  - a large points label; the end button bottom right ("Finish attacking →" / "End turn →", confirming if armies can still move);
  - round numbers in the log, which scrolls to the newest line;
  - score table styling; minors not counted as players; markdown rules; strength bars; bigger army counters; spent armies greyed out.
  - **The Switzerland join was a display problem, not a rules bug:** the join worked but showed nothing. Now it shows a log line ("marches to the guns from … (+N)"), a dashed arrow on the map, and "(joined from …)" in the battle window. A test checks every offered join.
  - **Limits:** a left-press on a movable counter drags it instead of panning the map; save/load and surrender keep one human seat (others become greedy).
- **To try it:** `GODOT=~/Downloads/Godot_v4.6.1-stable_linux.x86_64`, run `tools/godot_build.sh` in that worktree, then:
  - `$GODOT --path godot -- --new-game`
  - Europe as France: `$GODOT --path godot -- --play maps/europe-naval.json --ai greedy,greedy,greedy,greedy,greedy,greedy --rules '{"preset":"napoleonic-europe"}'`

## Next steps

1. **Playtest the Godot quick wins,** then merge `godot` into master. The merge brings it up to date with phase 4: Napoleonic landings and ship groups in the play UI.
2. **The rules design pass from playtest 1, closer to Shogun than Risk (in `plan.md`):**
   - undo until the first attack;
   - moving units between garrison and army;
   - garrisons moving 1;
   - one move-and-attack phase;
   - provinces allowed to drop to 0.
3. **Seasons** (`plan.md`): quarterly rounds, per-territory winter, harsh winters and late springs, and "Spring 1806" on screen.
4. **Europe balance round,** one agent working by pairs:
   - Edge nerfs paired with buffs for the middle powers, until scores approach 0.5. After phase 4 the targets are France and the Ottomans (high) and Austria and Prussia (low).
   - Scale province values so that almost nothing is worth 0.
   - A Switzerland mountain/fortress bonus.
   - Answer phase 5b's open questions first: the subsidy "leader" measure, personalities in balance runs, fortify-based garrisoning against uprisings, and guerrillas hitting Britain.
5. **Godot follow-ups:**
   - Windows export.
   - Animations: tweens and dice.
   - A defender prompt for retreat and join choices, which needs engine support.
   - Unit-type odds for garrison attacks.
6. **Later:**
   - Random events instead of cards.
   - Diplomacy and annexation penalties for minors.
   - Mercenaries.
   - Network multiplayer and WEGO (both kept possible by the design).
