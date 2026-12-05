# Napoleonic Europe: nations, starts and the `napoleonic-europe` preset (design)

Status: **balance round done (2026-12-01; "Balance round" below). Phases 1 and 3 implemented (2026-11-28), with the user's decisions of four rounds applied** (third round: "Phase 3 decisions" below; fourth round: "Round 4 decisions"; round 5a economy options: "Economy (round 5a)"; measurements in `docs/notes.md`, "Europe 1805: phase 3" , "Europe 1805: round 4 (game lengths, unrest)" and "Europe 1805: round 5a (economy)"). The decisions are recorded in `plan.md`, "Europe ruleset: decisions and playtest questions" (including the second-round update). Most are provisional until playtesting. Done: greedy's phase 0, and phase 1 (the scenario in the map, minor powers, trade zones, reforms, transports of 3, nation names in logs, viewer and play page; section 5). The first measurements are in `docs/notes.md`, "Europe 1805: phase 1". The questions still open are at the end.

The game is played on `europe-naval`: 61 territories, 10 regions and 13 seas, with Britain cut off by sea. It is asymmetric like Axis & Allies: the nations start unequal in land, armies and fleets, and every nation should still have a real chance. Earlier decisions by the user:
- Region-based starts.
- Fixed cards (escalating is dropped until mercenaries replace it).
- An invasion of Great Britain must be possible.
- Asymmetric maps, but contestable.

**One scenario only** (second round): the Napoleonic Europe game is the 7-nation 1805 scenario on `europe-naval`. There is no 6-nation variant and no land-only variant (`europe-napoleonic` stays as a plain test map, without a scenario).

## 1. Nations and starts (around 1805)

### Seven nations

The five great powers plus **Spain and the Ottoman Empire** (decision 1), so the scenario has **7 major powers**, plus 8 minor-power seats (below). **Every nation is always played** (decision 2): agents fill every seat without a human, so there are no special rules for fewer players.

Starting territories use the existing territories, as whole regions where history allows. Base income is `max(3, territories / 3)` plus region bonuses, plus the trade-zone income, minus a reform penalty (Russia and the Ottomans) until reformed. **There are no flat income bonuses** (decision 4): all extra income is something another player can take.

| nation | territories (count) | complete regions | land income | sea / other | land armies | ships (europe-naval) | marshals (start) |
|---|---|---|---|---|---|---|---|
| **France** | the 7 of France; Brabant and Flanders, Holland, Piedmont, Lombardy-Venetia (11) | France (+6) | **9** | | 38 | 1 fleet (Bay of Biscay) | Napoleon (Île-de-France), Davout (Brabant), Masséna (Lombardy) |
| **Britain** | the British Isles (5) | British Isles (+2) | 5 | **+3** from 3 trade zones | 16 | 4 fleets (Channel 2, North Sea 1, North Atlantic 1), 2 transports (Channel) | Wellington (Southern England), Moore (Northern England); 2 marshals |
| **Austria** | Austria, Bohemia, Hungary, Illyria, Transylvania (5) | Habsburg Lands (+4) | 7 | | 30 | | Archduke Charles (Austria), Mack (Bohemia), Archduke John (Illyria) |
| **Prussia** | Brandenburg, East Prussia, Pomerania and Posen, Saxony (ally), Silesia, Warsaw (6) | Prussia and Poland (+5) | 8 | | 24 | | Brunswick (Brandenburg), Blücher (Pomerania), Hohenlohe (Saxony) |
| **Russia** | the 7 of the Russian Empire (7) | Russian Empire (+5) | 8 | **−2** until reformed (cost 6) | 34 | 1 fleet (Baltic) | Kutuzov (White Russia), Bagration (Lithuania), Bennigsen (Kyiv) |
| **Spain** | the 6 of Iberia and Morocco, Portugal included (6) | Iberia (+2) | 5 | **+1** from 1 trade zone | 18 | 2 fleets (Iberian Atlantic, Western Mediterranean) | Castaños (Andalusia), Blake (León), Palafox (Aragon) |
| **Ottomans** | the 8 of the Ottoman Empire (8) | Ottoman Empire (+5) | 8 | **−1** until reformed (cost 4) | 26 | 1 fleet (Aegean) | Mustafa Bayraktar (Rumelia), Kör Yusuf Pasha (Anatolia), Ali Pasha (Albania) |
| 8 minor powers | see below (13) | | 1 each | | 35 | | |

Totals at the start: France 9, Britain 8, Austria 7, Prussia 8, Russia 6, Spain 6, Ottomans 7. The starting armies per territory (in `maps/europe-naval.json`, written by `tools/mapbuild/naval_maps.py`) keep every stack within its forage limit plus its marshal's train, so nobody pays attrition on turn 1.

How the asymmetry comes out:
- **France is strong and central.** It has the best land income, the most armies, three good marshals and the richest forage (the Paris basin and Flanders at 7). It borders every nation except Russia and the Ottomans. Its natural growth is into the minor German and Italian states, which complete the Rhine (+5) and Italy (+5).
- **Britain is rich at sea but small on land.** It has a modest army, the largest fleet and only two marshals. Three of its 8 income come from sea zones that a French or Spanish fleet can take away. It can't be reached without ships, and it can't reach anyone without them. Its levers are landings in Portugal, Holland, Denmark or Italy, and keeping enemy fleets out of its trade zones.
- **Russia is large but poor.** A penalty of −2 (below) offsets its safe position at the edge of the map, until it pays for reform. Its land feeds little too: forage is 3–4 everywhere, so a big army can't concentrate far from home without attrition.
- **Austria and Prussia are the buffers.** They have solid incomes but lie between France and Russia, with long borders: Austria has Hungary (degree 8), Prussia has Saxony and Warsaw (6).
- **Spain is the weakest** (6). It can grow cheaply into minor Italy and Sardinia by sea, or fight on France's other flank. Its silver is at sea and can be taken.
- **The Ottomans are large and peripheral.** They face Russia and Austria in the Balkans, and their Aegean fleet threatens Russia's warm-water ambitions. A smaller reform penalty (−1) stands for an army still waiting for Selim III's Nizam-i Cedid.

All numbers are a first guess, to be tuned in phase 5 by per-nation results (target: mean placement 0.35–0.65 for every nation).

### Sea-zone income (Britain's trade, Spanish silver)

Some sea zones are **trade zones**, each paying a fixed amount at the start of its controller's turn. This replaces the flat bonuses of the first draft, as decision 4 asked.

- **Control:** a player controls a sea zone if it has **at least one fleet there and no other player has a fleet there**. Transports don't count. A zone with fleets of two players, or with none, is controlled by nobody.
- **Who gains it:** the controller, whoever that is, provided it owns at least one territory on that zone's coast (a port to land the goods). A captor gains the income, so taking a trade zone moves income from Britain to France rather than merely removing it. A fleet that only contests the zone (both sides present) removes the income from both.
- **Amounts (first guess):**

  | zone | pays | starts with | why |
  |---|---|---|---|
  | English Channel | 1 | Britain | London's trade, Dover to Brest |
  | North Sea | 1 | Britain | the Baltic and Dutch trade |
  | North Atlantic | 1 | Britain | the Atlantic approaches and the colonies |
  | Iberian Atlantic | 1 | Spain | the silver fleets into Cádiz and Lisbon |

  The Baltic (grain and naval stores) and the Aegean (the Levant trade) are candidates for later, as contested prizes for Russia, Prussia and the Ottomans.
- **When it's checked:** at the start of the owner's turn, together with income, so a raid has to hold the zone through the victim's next turn to cost it anything. Each zone paid is logged as a `trade_income` event.
- **Agents (phase 3):** greedy's fleet job "hold or raid trade" (`trade_weight`) values a fleet move by the trade income it gains, denies an enemy (half weight) or gives up; the learned evaluation has a `trade_share` feature (weight 0 until a refit).
- **The Americas (tried in phase 3, removed in round 4):** see "Round 4 decisions", item 1.

### Reforms: Russia's and the Ottomans' penalties

Russia and the Ottomans each start with an **income penalty** that they remove by **spending reinforcement points** on a `reform` action (second round; it replaces the territorial and timed lifts of the first draft). The reform is bought once, in the reinforce phase, from the pool; the penalty is gone from the next turn's income.

| nation | income | penalty | cost | payback | why |
|---|---|---|---|---|---|
| Russia | 8 | −2 | 6 | 3 turns | the cost is a whole turn's reduced income (6): reforming in round 1 means placing nothing that turn |
| ~~Ottomans~~ | 8 | ~~−1~~ | ~~4~~ | | removed in preset round 4 (user decision): the Ottomans keep only the Janissary decay (−2 until a reform of 10, `politics.decay`) |

Both are starting points for playtesting (scenario data: `reform: {penalty, cost}` per nation). The heuristic agents (greedy, wolf, hahn, and greedy's rollouts in MCTS) reform when the penalty times the rounds left, capped at 10, times the success chance, exceeds the cost (`ai::util::reform_action`), which in practice means at the first turn the pool covers the cost. MCTS offers `reform` as a tree move and decides by search.

**Risky reform** (round 4, in the preset): a reform succeeds with 90% (`scenario_rules.reform_success: 0.9`); on a failure the points are spent and the penalty stays, and the reform can be tried again. Costs are unchanged. "The real choice is how quick to push it, not whether."

### Domestic unrest: Britain's fear of revolution (round 4, rule `scenario_rules.unrest`)

Britain watched the French Revolution with fear of its own: radical societies, the Irish rising of 1798, mutinies in the fleet. The rule makes Britain pay to keep order at home, or risk losing home territory to a rebel seat it must then retake.

- **Unrest** starts at 0. At the **start of each British turn** it rises by **1**, or by **2** when Britain has the highest income of the major powers (ties count). The richer Britain gets, the faster it rises.
- **Appeasing:** in its reinforce phase Britain may spend reinforcement points to lower unrest, 1 per point (action `appease {amount}`).
- **Revolt:** if unrest is still at least **6** at the **end of the British turn**, a random British home territory (the British Isles, held by Britain) **without a British marshal** revolts: the **Radicals** take it with **3 armies**, the British garrison there is lost, and unrest drops to 0. A marshal keeps order where he stands, so Southern and Northern England (Wellington, Moore) are safe while their marshals stay. If every home territory still held has a marshal, nothing revolts (unrest stays high).
- **The Radicals** are a minor-power seat (the 16th seat, last in turn order), with no territories at the start and no turns until a revolt wakes them. Their home is the British Isles: they are played by the `minor` agent, earn their British Isles territories held halved and rounded up, and attack British home territories at 1.5:1 (a revolt can spread). Britain retakes them like any minor territory, and other powers can land in them. A revolt that takes Britain's last territory eliminates it (cards to the discard pile).
- **Determinism:** the territory is picked on the game dice (only when a revolt happens, so games without the rule draw the same dice). Logged as `unrest`, `appeased` and `revolt` events (`docs/log-format.md`); the viewer shows "⚑ unrest N/6" in the legend and revolts in the action text.
- **Agents:** greedy, wolf and hahn pay exactly what brings unrest below the threshold, when the pool covers it and a revolt is possible (`ai::util::appease_action`): a revolt costs a territory and its garrison, far more than the point or two a turn. If the pool can't cover it, they pay nothing (the revolt comes anyway and resets unrest). MCTS has the same "safe" amount as a tree move, and may decline it.
- **Data:** `unrest: {rebels, rise, leader_rise, threshold, armies}` on Britain's nation in the scenario, and a minor nation `Radicals` with no territories. Off by default; see the round 4 measurements for the effect and the recommendation.

### Minor powers

The 1805 middle of Europe is a set of prizes rather than great-power land, as in history. It is held by **minor powers**, one seat each (second round: per-power seats replace a reserved neutral owner and a single "minors" seat):

| minor | territories (armies) | outside goal |
|---|---|---|
| Sweden | Sweden 3, Finland 2 | Norway (when it can attack at 2:1; at most 1 territory beyond home) |
| Denmark | Denmark 3, Norway 2 | |
| Hanover | Westphalia and Hanover 3 | |
| Bavaria | Bavaria 4, Baden and the Palatinate 3 | |
| Switzerland | Switzerland 3 | |
| Papal States | Papal States 2, Tuscany 2 | |
| Naples | Naples 3, Sicily 3 | |
| Sardinia | Sardinia 2 | |

Garrisons are at or under each territory's forage limit, so the minors start without attrition and can't build big stacks (attrition caps them at their forage).

**Rules for a minor seat** (`NationDef.minor`):
- **Income:** its home territories still held, halved and rounded up (`minor_income_per: 2`). No region bonuses, no trade, no cards. A minor that holds none of its home has no income; its turn starts in the attack phase.
- **Seats and turn order:** the minors come after the seven majors, each with its own turn. All minors together are **one non-scoring side** to the majors: they are left out of the placements, the arena's scores, `results.csv` (which has a row per major seat only), `tools/rescore.py` and `tools/fun_stats.py`, the learned evaluation's softmax and MCTS's evaluation. A game is won by conquest when one major power is left, whatever minors survive.
- **Duplicate tournaments** rotate agents over the 7 major seats; the minor seats are always played by `minor`.

**The `minor` agent** (`crates/ai/src/minor.rs`): a fixed heuristic with no search and no randomness.
- It reinforces where neighbours threaten, or next to a territory it wants back, staying within forage limits.
- It attacks only to retake its home (at 1.5 attackers per defender), or to take a goal target when weakly held (the goal's `ratio`) while it holds fewer than `max_extra` territories beyond home. It never expands otherwise and never fortifies.
- Goals are data in the scenario (`goal: {targets, ratio, max_extra}`); only Sweden has one now. More (Naples for the Papal States, Bavaria for Tyrol if a territory existed) can be added as data.

**MCTS** plays every minor seat with `minor::choose` inside the tree and the rollouts, without nodes or branching, and counts its rollout horizon in major powers' turns. So 8 extra seats cost a few cheap policy calls per round, not deeper trees. Batching all minors into one combined slot in the turn order was not needed: their turns are short (a few placements and at most a retaking attack), and the per-turn cost is in the majors' search.

### How starts are expressed: a scenario in the map file

An optional map field holds named scenarios (`MapDef.scenarios`, `crates/engine/src/scenario.rs`), and `SetupMode::Scenario` uses one. The map compiles and checks its scenarios when it loads (every territory owned once, marshals on their own land leaving a garrison, minors after majors).

```json
"scenarios": {
  "1805": {
    "name": "Europe 1805",
    "minor_income_per": 2,
    "trade_zones": {"English Channel": 1, "North Sea": 1, "North Atlantic": 1, "Iberian Atlantic": 1},
    "nations": [
      {"name": "France", "colour": "#2c4f9e",
       "territories": {"Île-de-France and Picardy": 11, "Brabant and Flanders": 9, ...},
       "marshals": [{"name": "Napoleon", "at": "Île-de-France and Picardy", "army": 9}, ...],
       "ships": [{"kind": "fleet", "sea": "Bay of Biscay"}]},
      {"name": "Russia", ..., "reform": {"penalty": 2, "cost": 6}},
      ...
      {"name": "Sweden", "colour": "#8c8c8c", "minor": true,
       "territories": {"Sweden": 3, "Finland": 2},
       "goal": {"targets": ["Norway"], "ratio": 2.0, "max_extra": 1}},
      ...
    ]
  }
}
```

- Rules: `"setup": "scenario"`, `"scenario": "1805"` (or the preset, section 2). Seat *i* plays `nations[i]`, so the arena's seat rotation over the major seats also rotates agents across nations. That makes agent comparisons fair on an unfair map, with no extra machinery. The number of players must equal the scenario's seats (15); `arena play`, `arena tournament` and the play page add the minor seats themselves when given the 7 majors.
- Territories and seas are named, not numbered, so the scenario survives a map rebuild. The builder (`tools/mapbuild/naval_maps.py`, `EUROPE_1805`; `--only-europe` rebuilds just this map) writes it into the map.
- Starting armies are all infantry. Marshal positions, army sizes and per-nation marshal counts (Britain 2, minors none) come from the scenario, and so do the starting ships.

## 2. The `napoleonic-europe` rules preset

A named preset, so the arena, the play page and logs can say `--rules napoleonic-europe` instead of a long JSON object. It expands to an ordinary `RulesConfig`, which the log header records, so old tools keep working.

| rule | value |
|---|---|
| map | `europe-naval` |
| setup | `scenario` 1805: 7 major powers and 8 minor powers |
| cards | **none** (round 5a; fixed before) |
| economy | **province income** (base values + home bonus), **no region bonuses**; city-only recruiting available as an option, off (round 5a) |
| minors | turtle mode, **fortress capital +3** garrison and forage (round 5a) |
| forage | on (map values, `start_of_turn` attrition) |
| marshals | on (scenario positions; 3 a nation, 2 for Britain); marshals embark with their armies |
| battles | on (joining by choice, retreat; garrison battles since the battle rules round) |
| units | on (cavalry 2, artillery 3, pursuit 2 dice at 3; since preset round 4 infantry attack 2 with no artillery bonus and the marshal die) |
| naval | on (transport cost 1, **capacity 3**); trade zones; ships move in groups (phase 4) |
| win | victory cities (section 3) with a named **game length**: short (sudden death at 7 VP), middle (9 VP, the default) or total domination (no sudden death); else conquest or the round limit (VP, territories, armies) |
| reform | risky: 90% success (round 4) |
| marshals | killed marshals stay dead (round 4) |
| max rounds | 30 |
| balance round | **fortresses** (walls), **scaled province income** (5 points a unit), every nation mechanic (uprisings, decay, reform after defeat, historical relations, subsidies) and **treaties** (section "Balance round") |

Implemented as `RulesConfig::preset("napoleonic-europe")`: `--rules napoleonic-europe` in the arena, or `{"preset": "napoleonic-europe", ...}` with overrides (arena and play page).

**Game lengths** (round 4): `scenario_rules.length` is `short`, `middle` or `total` (`GameLength`). The presets `napoleonic-europe-short`, `napoleonic-europe-middle` (the same as `napoleonic-europe`) and `napoleonic-europe-total` pick one, and so does an override such as `{"preset": "napoleonic-europe", "scenario_rules": {"length": "short"}}` (arena `--rules`, and the play server's rules, which accept `scenario_rules` on top of a preset). Total domination keeps the victory cities for the round-limit placements and for the agents, but has no sudden death. An explicit `scenario_rules.victory_vp` (a number) still overrides the length's threshold, for experiments and phase 3 logs. The log's setup line records `victory_vp` (0 for total) and `game_length`.

The preset has risky reform at 90% and dead marshals staying dead, and since round 5a the province economy, no cards and fortress capitals for the minors ("Economy (round 5a)" below; logs before round 5a recorded the old preset in full, so they replay unchanged). Options off by default: `scenario_rules.unrest` (domestic unrest), `trade_vp`, `reform_cost_factor`, `marshals.battle_dice` (kept off: it made games less decisive). Group movement is not in yet.

### Rule interactions that don't work yet

Found by reading the engine (`game.rs`, `naval.rs`, `units.rs`). Each item gives the minimal fix.

1. *Done (phase 1):* minor powers as ordinary seats marked `minor` (instead of a neutral owner), so no per-player array needs a guard. Up to 16 seats now (was 8).
2. *Done (phase 1):* `SetupMode::Scenario`; `reinforcement` adds trade-zone income and subtracts the reform penalty.
3. *Done (phase 4):* **Naval cargo is untyped.** Loading drops unit types (cheapest first) and landings are all infantry. *Fix:* give `Ship` a `Kinds` cargo, use `Load { units }` like `fortify_units`, and land typed units.
4. *Done (phase 4):* **Marshals embark** (decided). `Load` takes from the territory total and then calls `fix_units`, so an army's units can leave with the ship while the marshal stays ashore. *Fix:* `Load { marshal }` boards a marshal and his army onto the transports of a group in his territory's sea, up to their capacity. The marshal is aboard, sails with the group and lands with the cargo. He can't join battles from the sea (as "Naval hooks" in `rules-napoleonic.md` says), and he keeps his train once landed. An army of 18 needs 6 transports at capacity 3 (decided).
5. *Done (phase 4):* **Ships move one at a time** (decided: groups). Combat starts as each fleet enters a sea, so a group arriving ship by ship fights piecemeal. *Fix, to settle in phase 4:* an engine action `MoveShips { ships, to }` that moves a group with shared movement (the group's smallest moves left) and fights as one side, all its fleets together. Joining and splitting are free orders between moves. The UI moves groups by default and keeps per-ship moves. The single-ship `MoveShip` stays for agents and old logs.
6. *Done (phase 4):* **Landings ignore the Napoleonic combat model.** A landing is fought as a fight to the end: no salvo and no defending-army joining or retreat. (Unit types are now respected: see section 5, phase 0.) *Fix:* fight a landing as a typed army battle in which the attacker can't retreat. The defender keeps joining and retreat as standing rules. The landing penalty (`landing_first_round`: the defender fires a free first round, from the Napoleonic draft) fits here as a flag.
7. *Done (phase 4):* **The garrison cap after unloading.** An unload onto an own territory adds every unit to it, so it can raise a garrison above 6. A landing's survivors all move in. *Fix:* units beyond the cap stay aboard (own coast), or join a landed marshal's army (assault).
8. **Agents.** *Phase 4:* greedy plans marshal landings (`greedy_landing.rs`, below); the rest of this item is the earlier state.
   - Greedy's invasion plans (`greedy_invasion.rs`) count armies, not types or marshals, and they don't check the garrison cap. With the fixes above they stay legal, because the engine clamps.
   - Making the plans use marshals, ship groups and trade zones is a later agent step.
   - hahn and wolf use naval actions only through greedy-like defaults, so they stay legal.
9. **More seats.** Seven majors make a round 7 major player-turns (15 with the minors, which MCTS doesn't search). Greedy and wolf don't mind; MCTS looks less far ahead for the same iterations. The learned evaluation was trained on up to 6 seats; at 7 it is used as is.

## 3. Win conditions

Total conquest of 61 territories with seven unequal nations is long, and the current turn-limit order (territories, then armies) rewards sprawl, not the thematic goals.

**Victory cities with a round limit and sudden death** (capitals count 1 VP like any other city: decision 3):
- A scenario field `victory_cities` (territory to city name; implemented in the scenario rather than the map, as it's scenario data) marks 16 cities: Paris (Île-de-France), London (Southern England), Vienna (Austria), Berlin (Brandenburg), St Petersburg (Ingria), Moscow (Muscovy), Madrid (New Castile), Lisbon (Portugal), Amsterdam (Holland), Milan (Lombardy-Venetia), Rome (Papal States), Naples, Warsaw, Munich (Bavaria), Copenhagen (Denmark) and Constantinople (Rumelia).
- **Sudden death:** a player holding 9 VP at the end of a round wins outright.
- **Round limit** (30): placements by VP held, then territories, then armies, which is the current tie-break with VP put first.
- **Capitals** (phase 6, from "Cities, capital and treasury" in the Napoleonic draft): losing your capital halves income and stops mustering until it's retaken. Revisit capital VP only if testing shows capitals are ignored.

**Fit with the result scoring:**
- `GameResult` already holds ordered `placements`. Add `EndReason::Victory` with a `winner`, and order turn-limit placements by VP.
- In `arena::summarise`, a Victory game counts as decisive, like Conquest. `draw_score` then scores only true turn-limit games as draws, and `decisive_score` includes sudden-death wins.
- Mean placement stays the headline number. Seat rotation makes it fair across nations.

Per-nation objectives (A&A style) remain a possible later variant on top of VP.

## 4. Theme you could add cheaply

- **Nation names and colours** from the scenario. *Done (phase 1):*
  - The log `setup` line has `nations: [{name, colour, minor?}]`, `marshal_names`, the starting `ships` and the `trade_zones`.
  - The viewer and play page name seats by nation (legend, seat labels, action text) and colour them by nation (`setSeatColours` in `viewer/js/colors.js`); minor powers in greys. Logs without a scenario keep the seat slots.
  - Colours: France blue `#2c4f9e`, Britain red `#c0392b`, Austria ochre `#d8b04a`, Prussia slate `#3b4650`, Russia green `#2e7d4f`, Spain gold `#e2a13b`, Ottomans teal `#1f8a8a`, the minor powers in greys.
- **Marshal names** from the scenario.
  - The engine keeps ids; the setup line's `marshal_names` (by id) is in, the viewer doesn't show them yet. The badge would read "Davout ⚔12: 8i 2c 2a", and the action text would name him too.
  - A killed marshal is replaced from a short per-nation list (France: Ney, Soult, Lannes, Murat, Bernadotte).
- **Trade zones and the Russian penalty** shown on the map (a coin on each trade zone, tinted by its controller) and in the income breakdown.
- **Territory names** are already historical. VP territories get a star and a city label.
- **Event text** ("the Grande Armée takes Vienna", "Britain lands in Portugal", "the French fleet seizes the Channel trade"): templates in the viewer's action log, keyed on event plus nation.
- **Year and season:** round *r* is shown as spring/autumn 1805 + r/2.

## 5. Phased implementation plan

Each phase is small, with its own measure. The golden logs stay unchanged unless a phase says otherwise.

| phase | work | measured by |
|---|---|---|
| 0 (done; default flip pending) | Greedy's play on Europe: `compact_weight` (with `attack_threshold` 0.7) fixes its scattered territory; engine fix for landings under unit types (`docs/notes.md`, "Greedy on Europe") | greedy vs wolf/hahn on both Europe maps, controls on twin-seas and gen-1-42 |
| 1 (done) | Minor-power seats and the `minor` agent; `SetupMode::Scenario`; the scenario field in the map and builder; starting ships and marshal positions; trade-zone income; reforms; transports of 3; the `napoleonic-europe` preset; nation names, colours and marshal names in logs, viewer and play page | engine tests (`crates/engine/tests/scenario.rs`); golden logs unchanged; 7 greedy and a mixed field on 1805 (`docs/notes.md`, "Europe 1805: phase 1") |
| 2 | Marshal names in the viewer's army badges and action text; trade zones and reforms shown on the map and in the income breakdown; the play page's human controls for marshals (not there yet for any map) and reforms | viewer tests; the play page shows nations |
| 3 (done) | Victory cities: `victory_cities` scenario field, sudden death, VP tie-break, `EndReason::Victory`, arena scoring; the Americas, marshal, reform and trade options of the third round | turn-limit rate and game length (target: most games decided by round 30): 37% reach the limit with 7 greedy (`docs/notes.md`, "Europe 1805: phase 3") |
| 4 (done) | Naval with the Napoleonic rules: typed cargo, marshals embark, ship groups (`MoveShips`, combined fleet battles, join and split), typed landings as battles, the garrison cap on unload, the landing flag | engine tests; on `europe-naval`, invasions of Britain attempted and succeeded per 100 games (target: possible but rare, about 5–20%); trade income moved by raids |
| 5 | Balance pass: tune armies, garrisons, trade amounts, the reform penalties and costs, minor garrisons and goals | per-nation mean placement with 7 greedy and with a mixed field (target: every nation within 0.35–0.65) |
| 6 (treasury done) | Capitals (income halved, no muster), then treasury (built in phase 4, on in the preset) and mercenaries (which replace escalating cards) | games with a capital lost; comebacks (`tools/fun_stats.py`) |

## Phase 4 (built 2026-11-29): naval play under the Napoleonic rules, and the treasury

Rules (measurements and agent details in `docs/notes.md`, "Europe 1805: phase 4 and the treasury"):
- **Typed cargo:** ships carry units by type. `load` (a count, infantry first) and `load_units` (a mix) take free garrison units only; armies board with their marshal.
- **Marshals embark** (`embark`): a marshal and his best units board the empty, unmoved transports of a group in a sea his territory touches, up to their capacity (3 each: 6 transports for 18), using his march. At sea he can't join battles; he lands with the army and keeps his train. If the army's last transport sinks, he is lost at sea.
- **Ship groups:** `move_group` moves a group with its smallest moves left; its fleets fight as one side, and a group with a fleet may escort transports into a sea holding enemy fleets (they sink if the escort loses). `join_group` / `split_ship` are free; an army's transports stay together. Single-ship `move_ship` stays.
- **Landings are army battles:** the landing party can't retreat, so after the join phase (the attacker's land armies within reach may join) the battle is fought to the end; the defender joins and retreats by the standing rules. `naval.landing_first_round` (off): the defender fires a free first round.
- **Garrison cap on unload:** onto an own coast, units beyond the garrison room stay aboard; after a won landing, armies move in whole, garrison units up to the cap, extras join the lead army, the rest go back aboard.
- **Treasury** (on in the preset, no cap): `bank` ends placement and keeps the rest of the pool for later turns; an unspendable pool is banked rather than lost. Everything bought from the pool can use it. This also makes a reform costing more than a turn's income a real choice (saving for it), which the reform-size question above asked for.

Decisions taken while building: landings need the battle ruleset with unit types (other rule sets keep the one-shot landing); an embarking marshal uses his march (so he must start the turn on the coast); the legal-action list offers one join and one split per group (any other join or split is still legal); no treasury cap (muster room already limits what one turn can place).

## Phase 3 decisions (user, 2026-11-28, third round: answers to the phase 1 findings)

1. **A strong Britain is historical.** Instead of weakening it, give France (and Spain) a way to distract it: **the Americas**, an off-map colonial theatre that Britain must spend fleets to protect and France and Spain can raid. Implemented as the off-map sea **West Indies** (no coasts; lanes to the North Atlantic and the Iberian Atlantic), a colonial trade zone paying 2 to a controller with any port anywhere (scenario field `colonies`). With colonies in play, Britain's North Atlantic fleet starts there (`ShipStart.colonial_sea`). Rule `scenario_rules.colonies` (off by default; see the phase 3 measurements for the recommendation). *Reverted in round 4* (below).
2. **Games don't end because play is too grand-strategic.** Make battles more decisive, as rule options measured with victory cities: **stronger marshals** (`marshals.battle_dice`: extra melee dice hitting on 2, per level the marshal has gained, for the attacking lead marshal and the defending marshal) and **dead marshals stay dead** (`marshals.dead_stay_dead`: a marshal killed in battle never returns; a captured one still does).
3. **Britain being invaded is ahistorical, but the user likes it:** it stops Britain crushing every game. Kept; no change.
4. **Fragile minors are fine for now.** Diplomacy and penalties for outright annexation will change this later. No change (the sturdier-minors suggestions are dropped).
5. **Trade must count:** agents value trade zones. Greedy's fleet job "hold or raid trade" (`trade_weight`), a learned-evaluation feature `trade_share` (weight 0 until a refit), and optionally trade in the victory scoring (`scenario_rules.trade_vp`: VP per trade zone collected).
6. **Reform:** make it a decision, either by **higher costs** (`scenario_rules.reform_cost_factor`) or by **risk**: pay the cost, then a roll decides success (`scenario_rules.reform_success`; on a failure the points are lost and the reform can be tried again).
7. **Victory cities (phase 3), as in section 3:** 16 cities, sudden death at 9 VP held at the end of a round, a 30-round limit with VP first in the tie-break, `EndReason::Victory` counted as decisive. **Capitals count 1 VP** like any city.

## Economy (round 5a, 2026-11-28): options built for the phase 5 economy

The user's "Economy and recruitment", "Home-province income", "Minor powers need a real chance" and "Cards" items (`plan.md`). Every item is a rule option, off by default (classic maps and golden logs unchanged); measurements and the preset recommendation are in `docs/notes.md`, "Europe 1805: round 5a (economy)".

| option | rule |
|---|---|
| `region_bonuses: false` (top-level) | region bonuses no longer count towards income (classic maps keep them; the map file keeps the bonuses) |
| `scenario_rules.province_income` | income = the base values of the provinces held (`ScenarioDef.province_values`, unlisted 0) + a **home bonus** of the nation's own home provinces still held ÷ `home_income_per` (2), rounded up + trade − reform penalty; majors at least `min_reinforcement` (3) before trade. Minors earn the same (no trade, no floor), which replaces "home held ÷ 2" |
| `scenario_rules.city_recruiting` | units (`place`, `raise`) only in cities held: the 16 victory cities and 22 towns (`ScenarioDef.cities`); ships only in a sea touching an own city. Outside the nation's home (its starting territories) every unit and ship costs `away_cost` (2) times. A pool that can buy nothing (no city, or one point left for a doubled cost) is lost (`reinforcements_lost`) and the turn moves on |
| `scenario_rules.home_recruiting` | with city recruiting: every home province recruits too (at the home price); only conquests are limited to their cities |
| `scenario_rules.minor_turtle` | the `minor` agent favours its capital while threatened and fortifies from a quiet territory (keeping 2) into the home province in most danger, within forage |
| `scenario_rules.minor_fortress: N` | a minor's capital (its first home victory city, else first home town) holds and feeds N more units while the minor holds it (garrison cap and forage limit) |
| `card_bonus: "none"` | no cards are drawn, so none are traded |

**Province values** (1805): Paris, London, Vienna, Berlin, St Petersburg and Constantinople 2; Amsterdam, Milan, Bohemia, Hungary, Silesia, Saxony, Warsaw, Moscow, Kyiv, Madrid, Lisbon, Anatolia, Wallachia and every minor capital except Sardinia 1; the rest 0. With the home bonus an undamaged nation earns about its classic land income: France 10 (classic 9), Britain 5, Austria 7, Prussia 8, Russia 8, Spain 5, Ottomans 8 (before trade and reform), minors 2 (Sardinia 1; classic 1). Losing a home province costs its owner the base value plus half an army; a conqueror gains only the base value, so most conquests pay nothing but their city.

**Recruiting towns** besides the victory cities: Strasbourg, Brest, Toulon (France); Liverpool, Dublin (Britain); Prague, Buda, Trieste (Austria); Königsberg, Breslau (Prussia); Vilna, Kyiv, Sevastopol (Russia); Seville, Barcelona (Spain); Smyrna, Belgrade, Salonica (Ottomans); Stockholm, Hanover, Bern, Cagliari (minors). Every nation has at least two; every minor its capital.

**Agents:** greedy's placement targets are the cities where the pool buys a unit (counts capped by `GameState::place_cap`); greedy, hahn and wolf send any placement aimed off the cities to the nearest city (`ai::util::legalize_placement`, `GameState::nearest_recruit_site`); MCTS offers full placements on every city. Minors pick from the legal placements, so they recruit in their cities.

**What the play page and Godot UI will need** (not built): the prompt's `place.territories` already lists only the recruiting sites, `place.away` the cities outside home with `place.away_factor`, and `build.zones[].cost_factor` the ship price. The UI should mark cities (the setup line's `cities` and `victory_cities`), grey out other territories in the reinforce phase, show the price per unit on away cities and halve the count slider there, show province values and the home bonus in the income breakdown (setup `province_values`, `home_income_per`), and the fortress capital's larger garrison.

**Replay events** (Godot M2 follow-ups): `loaded` carries `units` (the types that boarded), and `army_size` reports an army's new size after musters, losses, attrition or boarding (`docs/log-format.md`); the viewer and the Godot replay read both.

## Nations (phase 5b, 2026-11-28): options built for the middle powers and the edge nations

`plan.md`, "Phase 5", items 1–7. Every item is a `nations.*` rule option, off by default; *since the balance round all of them are on in the preset* ("Balance round" above). Scenario data lives in the 1805 scenario's `politics` block, which adds five rebel seats (Radicals, Guerrillas, United Irishmen, Tyroleans, Serbs: minor seats with no territories, asleep until a rising; 20 seats in all). Measurements are in `docs/notes.md`, "Nations (phase 5b)".

| option | rule |
|---|---|
| `uprisings` | Territories with a resistance score (Spain's five provinces 0.10–0.15, Ireland, Bavaria (Tyrol), Serbia 0.05) may rise at the end of a turn of any holder other than their sympathy nation; the chance is multiplied by `near_factor` (2) when the sympathy nation holds a neighbour or has a ship on the coast, and is 0 where the holder has a marshal. The partisans (2) wear the garrison down by their number, or take the territory if the garrison is no larger. When the sympathy nation walks in (attack, blitz, march or landing), there is no battle: it takes the territory and `join_fraction` (1/2) of the partisans join it. Domestic unrest becomes the politics block's generic track (Britain: +1 a turn, +1 as income leader, +1 without all home territories, the larger of these two unless `unrest_add`, +1 with French troops on home soil; revolts pick a territory weighted by resistance, Ireland going to the United Irishmen). |
| `decay` | Spain's Bourbon decay: −1 income until a reform (cost 4), like Russia's and the Ottomans'. *Balance round:* Spain 3 for 15, and the Ottomans' Janissary decay 2 for 10. |
| `defeat_reform` | Austria and Prussia: losing the capital (Vienna, Berlin), or the army falling to half its start, unlocks a reform (cost 3) for +1 income a turn and 4 militia at once. |
| `relations: historical` | Starting β of AIs that play by attitudes seeded from the matrix (Britain −0.3 to France, +0.2 to Austria and Russia; Spain +0.2 to France; Austria and Prussia +0.1; ...), clamped to the human difficulty range where it applies. |
| `subsidies` | Britain may pay up to `subsidy_share` (1/2) of its turn's income to other major powers (`subsidy` action); the recipient gets it at its next turn. |

The 5b income terms sit on top of whichever income model is in play (province income or the classic one). Agents: greedy, wolf, hahn and MCTS appease, reform (counting militia), garrison likely risings, liberate sympathetic rebels first, and subsidise the friendliest major on the leader's border; rebels use the `minor` agent and spare their sympathy nation.

## Balance round (2026-12-01, branch `balance`): options and the preset

The user's balance decisions (`plan.md`, "Balance round"): fix the middle powers by pairs of nerfs and buffs, scale province values, a defence bonus for Switzerland, and choose which phase 5b options go into the preset. Measurements and the table of pairs are in `docs/notes.md`, "Europe 1805: balance round".

New rule options (all off by default; classic maps and golden logs unchanged):

| option | rule |
|---|---|
| `scenario_rules.fortresses` | Territories in `ScenarioDef.fortresses` have **walls**: extra defending infantry in every battle for the territory (blitz, attack, army battle, landing). Walls take the defender's hits first (after joined armies), are whole again at the next battle, never attack, move or eat, and are never reported as losses (`battle` events carry only real losses). `home_only` walls count only while the territory's home nation holds it. Needs unit types. Agents see them through `GameState::defence_kinds` / `defence_armies` and the battle and landing previews. |
| `scenario_rules.income_scale: N` | With province income: provinces pay **points** (`ScenarioDef.province_points`, unlisted `province_points_default` = 1, plus `home_points` = 2 per home province held); N points make one unit of income and the remainder carries over to the seat's next turn (`GameState::income_carry`). Trade, reforms, subsidies and unit costs stay in units (so N points each). |
| `nations.treaties` | Pairs in the politics block's `treaties` are at peace through round `rounds`: no attack, blitz, march or landing on each other's territory (fleets at sea still fight). Agents only see the legal moves, so nothing else changes for them. |

Agent change: `ai::util::leader` (who British subsidies are aimed against) ranks by VP first, then income (5b open question 1).

**Scenario data (1805), balance round:**
- **Province points** (scale 5): capitals 10; the other victory cities and rich provinces 5 (the round 5a values × 5); recruiting towns 2; every other province 1; home 2 per province. An undamaged nation earns about what it did: France 53 points (10, 3 carried), Britain 26 (+3 trade), Austria 33, Prussia 40, Russia 40 (−2 until reformed), Spain 28 (+1 trade), Ottomans 43 (−1). A conquered ordinary province now pays its conqueror 1 point (0 before); its owner loses 3.
- **Fortresses** (walls; `home_only` unless noted): the Alps (Switzerland, 3, for any holder: France can still take it, at a price), Theresienstadt and Olmütz (Bohemia, 2), Komárom (Hungary, 2), Magdeburg (Saxony, 2), Metz and Strasbourg (Champagne and Lorraine, 2), Lille (Brabant and Flanders, 2). The Silesian fortresses and Küstrin/Kolberg (Pomerania) were tried and dropped: with them Prussia was too strong, at Russia's cost.
- **Treaties:** the Third Coalition (Austria–Russia, 6 rounds), the German truce (Austria–Prussia, 6), the Treaty of Potsdam (Prussia–Russia, 6), the Peace of Basel (France–Prussia, 6), the Peace of Sistova (Austria–Ottomans, 4), the Treaty of San Ildefonso (France–Spain, 4).
- **Decay** (`nations.decay`): Spain 3 a turn until a reform costing 15 (was 1 for 4: Spain reformed at once and it did nothing); the Ottomans' Janissary decay 2 for 10, after their own reform (1 for 4).
- **Resistance** (`nations.uprisings`): Wallachia, Moldavia and Greece (0.05, sympathy Russia, as the Serbs), besides Serbia.

**The preset now** (`napoleonic-europe`, all lengths): everything of round 5a and phase 4, plus `fortresses`, `income_scale: 5`, and the nation mechanics: `uprisings` (with `join_fraction` 1/4), `decay`, `defeat_reform`, `relations: historical`, `subsidies`, `treaties`. Not used: `unrest_add`, city-only recruiting.

## Diplomacy (2026-12-02, branch `diplomacy`): offers, treaties, subsidies

The user's diplomacy round (`plan.md`, "Diplomacy round"). Measurements in `docs/notes.md`, "Europe 1805: diplomacy round". All rules are options under `nations` (off by default; classic maps, golden logs and earlier rule sets are unchanged).

| option | rule |
|---|---|
| `subsidies_general` | Any major power may pay any other major any amount up to its pool (reinforce phase, `subsidy {to, amount}`); `subsidies`' share cap and subsidiser list only apply without it. The receiver gets the points at the start of its next turn (`subsidy_received`). |
| `passive_unrest` | The politics block's `passive` entries (1805: Britain against France, rise 1): at the end of each of its turns the seat is **passive** if its rival is the VP leader and during the turn it paid no subsidy to a power fighting the rival, attacked nothing of the rival's (attack, march or landing), and has no army on the continent (in a territory that isn't its home). A passive turn adds `rise` to its next unrest rise (`unrest` event with `passive: true`). Subsidies themselves give no reward: Britain's nerf stays. |
| `breakable` | Treaties (starting ones and those made by offers) may be broken early with `break_treaty {with}` in the attack phase: every treaty with that power ends at once, the breaker's unrest rises by `break_unrest` (3), its betrayal count grows (every agent's friendliness towards it drops by `break_beta`, 0.15, per betrayal; the attitudes tracker lowers each AI's β the same way), and a `treaty_broken` event is logged. Attacks on the former partner are legal from then on. Every major gets an unrest track with this option: its own if it has one (Britain's numbers unchanged), else a quiet one (rise 0, threshold 6, revolt of 3 to the rebel seat in the politics block's `unrest_rebels`), so only breaking raises it. |
| `diplomacy` | Offers between majors (`offer {to, deal, rounds, payment}`, in the reinforce, place-after-trade or attack phase; one per power per turn, at most one pending): `peace` (non-aggression), `access` (military access, mutual) or `trade` (+`trade_income` income each a turn, scaled by `income_scale`; at most `trade_max` trade partners), for 1–12 rounds (`offer_rounds` is the default the prompt suggests), with an optional `payment` from the proposer's pool as a sweetener (paid only on acceptance; a payment alone is a subsidy). Every treaty keeps the pair at peace. |

**Answering an offer (human or AI).** There is no hidden information in the Europe game, so an offer is answered at once, during the proposer's turn, even in hot seat. The offer puts the game in phase `respond`: the **acting seat** (`GameState::actor()`) is the responder, whose only legal actions are `respond {from, accept}` (accept / reject); `current` stays the proposer, whose turn resumes in the phase it was in. The arena, `play` and the Godot client ask `actor()` for the seat to drive, the log's `player` is the acting seat, and the `play` prompt says it outright (`prompt.player` = responder, `prompt.current` = proposer, `diplomacy.respond` = the offer with its `from`, `deal`, `rounds`, `payment`, `until`), so a hot-seat client can show a hand-over screen ("France: Prussia offers you a trade treaty for 5 rounds — Accept / Reject"). AI responders answer at once by the shared rule below. Everything is a logged action, so network play and WEGO stay possible. The same mechanism (a short phase whose actor isn't the current player) is meant for the defender prompt later (retreat / join choices of the attacked player).

**Breaking is explicit.** An attack never breaks a treaty by itself; `break_treaty` comes first and costs what it costs. That keeps agent plans from breaking treaties by accident and gives a human a clear confirmation step.

**Military access: non-annexing moves.** `march_through {marshal, via, to}` (attack phase): an army with two marches left goes through `via`, land of a power that granted access, to `to`, a neighbour of `via` (a move into own land, or an attack, as `march_army`). It never stops in `via`, so no territory holds foreign units and there are no foraging rules to define: the army eats as it would at `to`. Walking out of `via` into a third power's land is an ordinary attack from `via`'s side (so a French army may cross Prussia to attack Austria while Prussia stays neutral).

**Agents** (`crates/ai/src/diplomacy.rs`; greedy, attitude agents and MCTS share it; MCTS considers only greedy's choice of offer, break or subsidy, so its tree doesn't grow):
- **Value of a deal** for a seat: peace with a power on its front is worth the units each side has there (more when the other side is stronger), less with the leader (−3) and more when the seat is fighting the leader elsewhere (+2); each further peace treaty is worth 2 less (one quiet flank is useful; peace everywhere stalls the game). Access adds the routes it opens for the seat minus those it opens for the other. Trade is worth its income, minus what the other side's gain is worth to a rival (the leader counts 1.5×, a stronger power 0.9×, a weaker one 0.4×). A payment adds to it.
- **Accepting:** the deal's value is positive and friendliness towards the proposer is at least −0.1 (0.1 for trade), or the seat is desperate (last in VP with income below the median, or the leader has 1.5× its units on their front) and the deal is worth more than −1.
- **Proposing:** at most one offer a turn, in the reinforce phase, the best positive deal it predicts the other side accepts (the rule is public), without a payment if possible, else with a quarter of its pool as a sweetener.
- **Subsidies:** a non-leader pays a power fighting the leader only when it is exposed to the leader by sea without a land border, or the leader is its `passive` rival (Britain qualifies either way); friendliness ≥ 0; a quarter of its income.
- **Breaking:** greedy breaks only when its best two attacks on the partner win with p ≥ 0.9 and their gain is more than twice the cost (the unrest, the friendliness lost, the trade lost, a revolt if the unrest reaches the threshold, the partner's units on the front), it is clearly stronger (1.3× income + 2×VP), its friendliness is ≤ 0.15, the treaty has more than a round to run, and the partner isn't fighting the leader.

**Scenario data (1805):** `unrest_rebels`: France → Guerrillas, Austria and the Ottomans → Serbs, Prussia → Tyroleans, Russia and Spain → Radicals (the existing rebel seats; they only matter after breaking); `passive`: Britain against France, rise 1.

**The preset now** (`napoleonic-europe`, all lengths): the balance round's preset plus `subsidies_general`, `passive_unrest`, `breakable` (`break_unrest` 3, `break_beta` 0.15) and `diplomacy` with `trade_income` 0 (no trade treaties; `offer_rounds` 5). Trade at +1 or +2 a turn (with at most 1 or 2 partners) was measured and left out: it made more games reach the round limit and sank the Ottomans, with whom no one is friendly enough to trade. `trade_income: 2` turns it back on.

## Standing access, offer risk, long games (2026-12-03, branch `diplomacy2`)

The user's second diplomacy round. Measurements and the long-game diagnosis: `docs/notes.md`, "Europe 1805: long games, offer risk, standing access".

**Standing access** (`nations.access_stay`; needs `diplomacy`, marshals and unit types): `march_army` (or `march_through`) may end in the land of a power that granted military access. The army stays there as a **guest**: the territory keeps its owner and the guest's units are counted in its `armies` (so the defence and the replays need nothing new), but they belong to the guest (`GameState::army_total` credits them to their nation; garrison = armies − every army's units; the host's muster room and "an army holds it" ignore guests; the host always keeps a unit of its own there).

| rule | choice |
|---|---|
| battles | A guest defends the territory it stands in: its units are part of the defence and **take the losses first** (then the host's garrison, then the host's armies). It does not join the host's battles elsewhere (the standing join rule is the defender's own armies). If the territory falls the guest is lost with it (captured or killed as any defending army). A power **at peace with the guest** may not attack, march into or land on the territory it stands in (the treaty protects the army). |
| forage | The guest's train adds to the territory's forage limit, as any army's. Attrition there (at the host's turn) falls on guests first. |
| overstay | At the end of the guest's turn, for each guest army in a territory at or over its forage limit that **no enemy borders** (a living major other than the two, at war with the host or the guest): the guest's unrest rises by `guest_unrest` (1; with an unrest track, which every major has under `breakable`); over the limit the host's friendliness toward the guest falls by `guest_beta` (0.05) for good (`GameState::grievance`, used by the agents' friendliness and the attitudes tracker). `overstay` event. |
| access ends | At every turn start (expiry) and at once when a treaty between the two is broken, a guest without access goes to the **nearest territory of its own** (breadth first over land; `army_expelled`); with no land of its own it disbands. A guest whose nation is eliminated disbands. |
| uprisings | Any army, a guest's too, keeps order where it stands (no uprising or revolt there). |

**Agents:** greedy (and MCTS, which keeps greedy's marches) scores a stay as a move (the targets it opens), plus the defence of a partner territory that a power at war with both outnumbers (half the excess, up to the army, ×1.5 for a victory city), minus the overstay cost where nothing threatens it (1 per point of unrest, 20 per 1.0 of friendliness); a guest that overstays gains that cost back by leaving. wolf and hahn never stay (their attacks skip land they may not attack). In practice greedy stays about 9 times a game, overstays almost never (0.01 a game) and is expelled about once a game when access lapses.

**Prompt** (`crates/play`, `diplomacy`): `stays` (marches that would end as a guest, with `threatened`, `at_limit`, `over_limit`, `guest_unrest`, `guest_beta`), `guests` (the seat's armies abroad) and `hosted` (foreign armies on its land), each with the territory's armies and forage limit, the access treaty's last round and the grievance so far.

**Offer risk (agents only):** to another AI a proposer sometimes tries its luck: on about one turn in four, a deal worth at least 2 more to it than its best sure offer that the responder might still take (worth no less than −1 to it by the public rule). These may be refused (about 0.4 a game of 10 offers). **To a human seat only offers good for the human on their own merits** (`diplomacy::reasonable_for_human`: positive value by the public rule without the "desperate" clause, and not from a power the human is hostile to). Human seats are a setup/agent flag, not a rule: `Agent::is_human` (the play server's human seats, and any seat with an attitude role `human=...`), passed to every agent as `ActContext::humans` by the match driver.

**Agent fixes from the long-game study:** neighbours at peace through the next round are no threat and no target (`GameState::safe_from`; `util::threat`, `util::is_border`, greedy's march targets, wolf/hahn target distance), so garrisons and armies leave quiet borders for real fronts; MCTS keeps only the naval moves greedy considers (it bought about 15 transports a game and landed 2).

**The preset now:** the diplomacy round's preset plus `access_stay` (`guest_unrest` 1, `guest_beta` 0.05). Rule proposals for the long games (not adopted): `scenario_rules.victory_vp: 8` (an existing option) or a longer limit (planned with seasons).

## Battle rules (2026-12-05, branch `battles`)

The user's battle-rules round: is defence too strong, and should garrisons fight battles? Four rule options; measurements in `docs/notes.md`, "Europe 1805: battle rules" (`runs/battles/run.sh`, `tools/battle_stats.py`).

| option | rule | in the preset? |
|---|---|---|
| `units.infantry_attack` (1), `units.supported_attack` (2) | Infantry attack value without / with an artillery beside it. Experiment 1 tried attack 2 (support then adds nothing, or 3 as a small bonus). | no |
| `units.marshal_die` (off) | In every melee phase of an army battle the attacking lead marshal rolls one die at cavalry's attack value (3) and a defending marshal one at cavalry's defence value (2). No pursuit, no screen, never a casualty; not in the opening salvo, the free round of a retreat or skirmishes. Estimates (`units::Combat`) include it. | no |
| `battles.garrison` (off; **on in the preset**) | **Garrison battles:** a garrison attack (`blitz`, or `attack` as the same) opens an army battle instead of a skirmish. Every free garrison unit of the province attacks and fights from where it stands; the attacker's armies within reach may join (`join` phase), the defender joins and retreats by the standing rules, and after each round the attacker presses on or retreats (a free round and pursuit, on the garrison's province). A win: the garrison occupies as after a skirmish (its survivors up to three at least, up to the garrison cap), joined armies follow only as forage allows (if the garrison fell, the largest surviving army advances). A garrison that attacked and didn't conquer can't attack or move again that turn (no salvo-retreat-attack loops). The first joined army's marshal leads (level, marshal die). Classic rules keep the skirmish. | **yes** |
| `naval.squadrons` (off), `naval.squadron_capacity` (3) | **One naval unit type:** fleets ("squadrons", 3 points) carry up to `squadron_capacity` units and fight at full strength loaded; their cargo is lost if they sink. Transports can't be built and the scenario's two British transports are left out. Groups, `load`, `embark`, landings and trade seas work as before (a loaded squadron is a fleet: it holds a trade sea, escorts and is escorted). | no (recommended as an option to try with humans; see the notes) |

**Agents.** Garrison battles need nothing new from most agents: the legal list offers `blitz` for a garrison attack, which every agent already plays, and the `join` / `battle` phases are the army battle's (greedy, wolf, hahn and MCTS decide joins and retreats by their army rules; minors press on while the typed odds are 0.3 or better). greedy judges garrison attacks by the typed estimate of the battle with the defender's standing joiners (`greedy:garrison_odds`, on by default; `GameState::preview_garrison_battle`), after a count-odds prefilter that keeps it as fast as before. Squadrons: `GameState::carrier(kind)`, `carrier_kind()` and `cargo_cap()` say which ships carry; greedy's landing builds, embarking and naval play (`greedy_landing`, `greedy_naval`, `sea.rs`) use them, and a squadron build is valued as the better of carrying and fighting. Combat values for estimates come from `GameState::combat()` / `march_combat(to)` / `battle_combat()`.

**Prompt and logs.** `attack[].battle` (garrison battles), `nap.battle.garrison` (the garrison's units in the battle), `build.squadron_capacity`; `ships[].capacity` is the carrier's. The replay text and the viewer read a garrison attack as "attacks X from Y with the garrison" and add later rounds to its arrow; the viewer shows a squadron's cargo. `docs/log-format.md`, "Battle rules round".

## Rules round 3 (2026-12-05, branch `rules3`): counters, host unrest, staying regardless, rookie marshals

The user's brief after the second diplomacy round and the Godot playtest notes. Measurements: `docs/notes.md`, "Europe 1805: rules round 3". Every rule is an option (off by default; older rule sets and logs are unchanged); all are in the preset.

| option | rule |
|---|---|
| `nations.counter_offers` | Answering an offer the responder may **counter** (`counter {from, deal, rounds, payment}`): another deal kind, another length, or a payment (always from the proposer's pool to the responder; up to the proposer's pool). One counter per offer: the proposer (now the acting seat, `GameState::actor()`) only accepts or rejects it (`respond {from: responder, accept}`). Events `offer_countered`, then `offer_answered` with `counter`. The canonical counters of `legal_actions` ask a quarter or half of the pool and/or half the rounds, or the other deal kinds; any legal terms are accepted. |
| `nations.overstay_host_unrest` | The overstay unrest (`guest_unrest`, at or over the forage limit with no enemy near) goes to the **host**, whose people resent the foreign army, not to the guest. The host's friendliness penalty over the limit (`guest_beta`) is unchanged. `overstay` events carry `host_unrest`. |
| `nations.access_end_choice` | When access ends (expiry at a turn start, or the **host** breaking the treaty), each guest army chooses (phase `access_end`, the guest's owner acting; event `access_lost`): `access_end {marshal, stay: false}` leaves for the nearest own territory as before, `stay: true` **stays regardless** (Napoleon in Spain, 1808). A breaker's own guests in the victim's land still leave at once (it chose to break; it may attack instead). |
| `marshals.rookies` (`rookie_turns` 2) | A **killed** marshal returns 2 of the owner's turns later as a **rookie**: the next name in the nation's `rookies` list in the scenario (cycled with a numeral), movement 1, supply 0, no wins, an empty army at the largest own territory (`marshal_rookie`, then `marshal_placed`). Takes precedence over `dead_stay_dead` (kept as an option). Captured marshals return as before. |
| `marshals.level_wins` (2) | Victories per level (1 before). `marshal_victory` carries `no_level` when a win gives none. |
| `marshals.level_after_turn` | Levels won take effect **after the turn**: they are held (`Marshal::earned`) until the end of the current turn, so the owner spends them from its next turn and a victory can't buy an extra march in the same turn. |

**Staying regardless, the model.** The simplest consistent one: staying is a breach, and the army turns on its host where it stands. (1) It counts as breaking a treaty: every treaty between the two ends, the guest's unrest rises by `break_unrest` and its betrayal count grows (every power's friendliness drops by `break_beta`), with a `treaty_broken` event, even if no treaty was left (access had simply expired). The host's own guests in the breaker's land then choose in turn. (2) The army fights everything else on the territory (the host's garrison and armies, and any third guest there) **at once, to the end**: a typed battle with the opening salvo, no walls (the army is already inside), no retreat and no joins (`stayed_regardless` with both sides' losses by type). Winning, it takes the territory (the host's marshals there are lost; elimination as any conquest); losing, the army is destroyed and its marshal killed or captured. Not allowed on the host's last territory. So "host and guest are at war and the army stands in the host's land" never lasts beyond the decision: there is no state where two hostile powers share a province.

**Britain's third marshal:** Stuart (Maida, 1806) in Southern England, leading an army of 3 (Southern England starts with 9 units instead of 7: +2 units for Britain; with 1 unit taken from Wellington's garrison Britain gained nothing). Placed in Ireland, he would keep order there and stop Irish revolts (a marshal's province can't revolt), so he starts in Southern England with Wellington. Rookie lists: France Ney, Murat, Soult, Lannes, Bernadotte, Augereau, Suchet, Marmont, Victor, Mortier, Junot, Bessières; Britain Beresford, Hill, Graham, Picton, Craufurd, Paget, Hope, Abercromby; Austria Schwarzenberg, Hiller, Bellegarde, Kienmayer, Liechtenstein, Radetzky, Klenau, Hohenzollern; Prussia Scharnhorst, Gneisenau, Yorck, Bülow, Kleist, Rüchel, Lestocq, Tauentzien; Russia Barclay de Tolly, Wittgenstein, Buxhoeveden, Tormasov, Miloradovich, Raevsky, Dokhturov, Platov; Spain La Romana, Cuesta, Ballesteros, Reding, O'Donnell, Areizaga, Freire, Venegas; Ottomans Hurshid Pasha, Hüsrev Pasha, Celaleddin Pasha, Pehlivan Pasha, Derviş Pasha, Ahmed Pasha, Mehmed Ali, Ibrahim Pasha.

**Agents** (`crates/ai/src/diplomacy.rs`; greedy, MCTS outside its tree, wolf and hahn through `util::scenario_action`; all through `diplomacy::interlude_action` in `respond` and `access_end`):
- **Countering:** a responder that refuses an offer counters when a small change makes it acceptable: the same deal asking for **just enough** payment (whole points, the least that makes the deal worth more than nothing to it) and/or fewer rounds (half, or 2), or another deal kind; only terms the proposer accepts by the public rule (to an AI proposer), or terms worth something to a **human** proposer on their own merits (no "take it or leave it" demands). Of those, the smallest ask. A proposer answers a counter by the same acceptance rule as any offer (the payment now a cost).
- **Overstaying:** a guest's cost of overstaying is now half a point at the limit (the risk of losing access) plus the friendliness cost over it; a **host** breaks with a partner whose overstaying armies would cost it more unrest over the rest of the access treaty (plus a revolt if it reaches the threshold) than breaking (`break_cost`, doubled when a guest would likely win if it stayed regardless).
- **Staying regardless:** only when the army beats the defenders with p ≥ 0.85 and p × the territory's worth (1, +5 for a victory city, + its income) is more than twice the breach (`break_cost`) plus half its expected losses.
- Levels and rookies need nothing new (rookies are ordinary marshals; greedy spends levels when the engine offers them).

**Prompt** (`crates/play`, `diplomacy`): `respond` has `counter` (these are counter terms, answered by the proposer) and `answer_to` (the `from` of the `respond` action); `counter` (absent once countered) lists the deals, `max_rounds` and `max_payment` a counter may use; `access_end` names the army, host, territory, units and defenders, `can_stay`, the estimated `p_win`, the breach's `unrest`/`unrest_after`/`revolt`/`friendliness_loss`, and `leave_to`; `stays` and `guests` carry `host_unrest`. Marches (`nap.marches`) carry the marshal's `name`, `earned` (levels usable next turn) and `wins_to_level`.

## Preset round 4 (2026-12-05, branch `preset4`): infantry attack, marshal die, Ottomans, difficulty labels

User decisions applied to `napoleonic-europe` (measurements: `docs/notes.md`, "Europe 1805: preset round 4"):

| change | where | note |
|---|---|---|
| Infantry attack **2** (`units.infantry_attack` 2) | preset | `units.supported_attack` is 2 as well: **no artillery bonus** for infantry. The battle round found the bonus adds nothing measurable; with the full preset, support 3 cost France .14 with 7 greedy (.569 → .431) and changed little else, so the simplest rule stays. Artillery keeps its own attack 2 and salvo. |
| **Marshal die** on (`units.marshal_die`) | preset | The attacking lead marshal rolls one die at 3, a defending marshal one at 2, in every melee round of an army battle (also a garrison battle with a joined army). |
| **No Ottoman reform penalty** | scenario data (`tools/mapbuild/naval_maps.py`) | The Ottomans no longer start at −1 income until a reform of 4. Russia's reform (−2 for 6) stays. The Ottomans' **Janissary decay** (−2 until a reform of 10, `politics.decay`) stays and now applies alone from the start: with the change the Ottomans place .463 (7 greedy) / .505 (mixed); without it .337 / .459 under the new battle values, so the decay is not the problem. |

Infantry attack 2 and the marshal die each sank the Ottomans with 7 greedy in the battle round (.23–.30). With both on and the reform penalty kept they place .337; removing the penalty brings them to .463 and Prussia back from .686 to .621.

### Difficulty labels

Every major has a `difficulty` (`easy`, `normal`, `hard`, `very_hard`) and a one-line `blurb` in the scenario data (`NationDef`). The engine ignores them. They are for a start screen and show in the play API's map list (`scenarios[].nations[]`: `nation`, `colour`, `difficulty`, `difficulty_label`, `blurb`), in a scenario session's `seats[]`, and in the Godot `options()` as `scenarios[].nation_info` (`nations` stays the list of names). The labels say how hard it is to **win** with the nation against the agents, not how hard it is to survive.

**Criteria.** Base: the nation's mean place score averaged over the 7-greedy field (600 games) and the mixed field (210 games) with the final preset. **Easy** ≥ .55, **Normal** .47–.55, **Hard** .42–.47, **Very hard** < .42. Then one step harder if the nation wins outright (sudden death or conquest) in under 2% of games in both fields. Re-derive them after a balance change (`tools/preset4_stats.py RUN...`).

| nation | place g / m (mean) | outright wins g / m | label | blurb |
|---|---|---|---|---|
| Prussia | .621 / .567 (.594) | 22% / 13% | Easy | Compact and rich on the north German plain, neutral at first by treaty: the most frequent winner. |
| Austria | .532 / .570 (.551) | 6% / 8% | Easy | A rich heartland with fortress lines, three marshals and coalition treaties that keep its flanks quiet early. |
| Russia | .498 / .500 (.499) | 12% / 10% | Normal | Vast, far from danger and rich in men, but slow: its reform costs a whole turn's income. |
| France | .569 / .422 (.496) | 5% / 2% | Normal | The strongest army and the best marshals, but every neighbour is an enemy and few cities fall to it for good. |
| Ottomans | .463 / .505 (.484) | 10% / 10% | Normal | A sprawling empire with room to grow, held back by Janissary decay and restless Balkan provinces. |
| Spain | .449 / .511 (.480) | 0% / 0% | Hard (Normal, +1 for no wins) | Far from the action and in decay: it must save 15 for a reform and rarely reaches enough cities to win. |
| Britain | .368 / .425 (.397) | 0% / 0% | Very hard | An island fortress with the strongest navy: almost never conquered, but with few cities in reach it almost never wins. |

Britain and France were expected to be easy. Britain is easy to **survive** with: it is never eliminated in the mixed field and has a safe home. But it has never won outright in any measured run, even with a 100-round limit, because few victory cities are within its reach. France places well against greedy (.569) but poorly in the mixed field (.422), and it rarely wins outright. Austria is just over the Easy line (.551).

## Round 4 decisions (user, 2026-11-28: answers to the phase 3 measurements)

1. **The Americas: reverted for now.** The West Indies sea, the `colonies` scenario field, `ShipStart.colonial_sea`, `scenario_rules.colonies` and their tests and viewer bits are removed (the map is back to 13 seas; other sea ids never changed). *Why:* as built it was a gift to Britain, not a distraction: Britain held the box 23 turns a game and grew stronger (.819 → .855 with 7 greedy), because France and Spain have no fleets to raid with and greedy won't build them (a raid-building variant and a French squadron in the box were tried too). *For a later revisit* (the user's idea: France should be able to distract Britain): a privateering rule (an enemy fleet in the box stops colonial income without winning a battle), colonial squadrons for France and Spain, or ship groups from phase 4 first.
2. **Reform: risky at 90% in the preset**, costs unchanged ("the real choice is how quick to push it, not whether").
3. **Marshals: dead stay dead in the preset** (for tension, though it doesn't show in the numbers). Battle dice stay off (the option remains, unused).
4. **Game length by VP, named:** short, middle and total domination (no sudden death; only elimination or the round limit), as `scenario_rules.length` and the presets `napoleonic-europe-short`, `-middle` (default) and `-total` (section 2). Thresholds chosen from the round 4 measurements: short 7 VP, middle 9 VP (of 16).
5. **New: Britain's domestic unrest** (section 1, "Domestic unrest"), a rule option emulating the fear of a French-style revolution: Britain pays or risks home territories revolting to a rebel seat it must retake.

## Decisions (user, 2026-11-28, two rounds) and what's still open

Decided, provisionally until playtesting (full text in `plan.md`):
1. Seven nations, with Spain and the Ottomans both in; one scenario only (no 6-nation or land-only variants).
2. Agents fill every nation that has no human, so there are no rules for fewer players.
3. Capitals count 1 VP.
4. No flat income bonuses: trade comes from sea zones (Channel, North Sea, North Atlantic for Britain; Iberian Atlantic for Spain; 1 each).
5. Russia and the Ottomans have income penalties removed by paying for reform.
6. Marshals embark, ships move in groups, and groups fight as one side (combined fleet battles, phase 4). Transport capacity 3.
7. Minor powers instead of neutrals: one seat per minor power, run by the cheap `minor` agent, one non-scoring side to the majors, with small outside goals.

Still open (proposals above; to settle in playtesting or when the phase starts):
- **Trade-zone control:** is "at least one fleet, no other player's fleet" right, and the captor gaining it with a port on the zone? Should the Baltic and the Mediterranean become trade zones?
- **Reform sizes:** Russia −2 for 6, Ottomans −1 for 4 (proposed). Agents reform at once, so as tuned the reform is a first-turn tax; a larger cost (a two-turn saving) would make it a real decision.
- **Minor-power income** (home held, halved, rounded up) and goals (Sweden only so far).
- **Game lengths:** short 7 VP, middle 9 VP, total domination (round 4 measurements: the round limit is reached in 12% / 44% / 94% of 7-greedy games and 4% / 19% / 98% of mixed-field games).
- **Domestic unrest:** off by default; whether to put it in the preset, and its numbers (rise 1, +1 as income leader, threshold 6, 3 rebel armies): see `docs/notes.md`, "Europe 1805: round 4 (game lengths, unrest)", recommendations.
- **Invasions of Britain:** since phase 4 (marshals embark, landings as battles, greedy's landing plan) attempted in about a quarter of games and successful in 12–16 per 100 (`docs/notes.md`, "Europe 1805: phase 4").
- **Greedy's defaults:** flip to `compact_weight=1, attack_threshold=0.7` after the `difficulty` branch merges (decided; plan.md).
