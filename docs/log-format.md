# Map and game log formats (v1)

This is the contract between the Rust engine/arena (writer) and the viewer (reader).
Change it deliberately: bump `version` in the header for incompatible changes.

Identifiers:
- Territories, regions and players (seats) are zero-based integer ids.
- Players are referred to by `seat` (0..n-1).

## Map file (`maps/*.json`)

```json
{
  "id": "twin-seas",
  "name": "Twin Seas",
  "width": 1000,
  "height": 700,
  "regions": [
    { "id": 0, "name": "Northreach", "bonus": 3 }
  ],
  "territories": [
    { "id": 0, "name": "Frostholm", "region": 0, "x": 100, "y": 80 }
  ],
  "adjacency": [[0, 1], [0, 2]]
}
```

- `width` and `height` set the coordinate space. `x` and `y` are in that space, with the origin at the top left and y increasing downwards (as in SVG).
- `adjacency` lists undirected edges, each pair only once.
- A territory may have an optional integer `forage`: the armies it feeds under the forage ruleset (`docs/rules-napoleonic.md`). Without it the engine uses the region-based formula.
- No polygons yet. Draw territories as nodes and adjacency as edges. Edges between territories in different regions are worth highlighting (e.g. dashed).

### Optional shapes file (`maps/<id>.shapes.json`)

```json
{"id": "us-states", "width": 1000, "height": 620,
 "territories": [{"id": 0, "paths": [[[x, y], [x, y], ...], ...]}]}
```

- Same coordinate space as the map file, with y pointing down. Each path is one ring and is implicitly closed (the first point is not repeated).
- A territory may have several rings: islands, or holes such as lakes. Draw them with the even-odd fill rule.
- Shared borders are identical between neighbours.

## Game log (`*.jsonl`)

The file has one JSON object per line, and every line has a `type` field. A complete game is laid out as:

```
header
setup
action*        (one line per agent decision, in order)
turn_end*      (interleaved: written after the action that ended the turn)
result
```

### `header`

```json
{"type":"header","version":1,"ruleset":"risk","map_id":"twin-seas","map_file":"maps/twin-seas.json",
 "seed":42,"rules":{ "...": "rules config object, informational" },
 "players":[{"seat":0,"name":"greedy#0","agent":"greedy","config":{"attack_threshold":0.7,"compact_weight":1.0,"...":"..."}}]}
```

`config` is the agent's effective parameters. Some fields at their default value are left out, so a missing field means that field's default *when the log was written*. So changing such a default means writing that field always from then on. That happened once: greedy's `compact_weight` was left out at 0 until 2026-11-28, when the defaults became `compact_weight=1, attack_threshold=0.7`. It is always written now, so a greedy config without `compact_weight` (an older log) means 0. `attack_threshold` was always written. The MCTS config doesn't record the greedy used for its rollouts and priors: before 2026-11-28 it was the old default greedy.

`map_file` is relative to the repository root. A viewer should also let the user load the map by hand.

In a scenario game (`rules.setup = "scenario"`), a minor power's player entry has `"minor": true` (agent `minor`, name `minor#<seat>`). Minor seats come after the major powers.

Games played by people through `crates/play` (logged under `runs/human/`) use the same format. A human seat has `"agent": "human"`, `"config": {"name": "<name>"}` and `"name": "<name>#<seat>"`, and its actions have no `decision`. That holds on naval maps too: a human's `build`, `load`, `move_ship` and `unload` actions and their events are exactly as an AI's (version 2, `"ruleset": "naval"`).

### `setup`

This is the state right after territories are dealt and before any decision.

```json
{"type":"setup","owner":[0,1,2,0,...],"armies":[1,1,1,1,...],"current":0,"phase":"setup_place"}
```

`owner[t]` and `armies[t]` are indexed by territory id. With the marshal ruleset the line also has `marshals`: a list of `{id, owner, territory (null while lost), units, moves_left, movement, supply, pending, wins, away}`; `turn_end` lines carry the same snapshot. Army units are part of `armies[territory]`. With the default `deal_and_random_place` setup, starting armies are already placed and `phase` is `reinforce` (turn 1 has begun). With `deal_and_place`, `phase` is `setup_place` and placement decisions follow.

**Scenario setups** (`rules.setup = "scenario"`, `docs/europe.md`) add:
- `scenario`: `{key, name}`, e.g. `{"key": "1805", "name": "Europe 1805"}`.
- `nations`: per seat, `{name, colour}` plus `"minor": true` for a minor power, and `"rebels": true` for a rebel seat (domestic unrest: a minor power with no starting territories, not alive until a revolt gives it one). Viewers name and colour seats by it.
- `marshal_names`: names by marshal id (marshal ruleset).
- `ships`: the ships at sea at the start, `[{id, owner, kind, zone}]` (`kind` is `fleet` or `transport`; no cargo). Other setups start with none, and every ship appears with `ship_built`.
- `trade_zones`: `[{zone, amount}]`, the sea zones that pay their controller. (Phase 3 logs with `scenario_rules.colonies` also list the off-map West Indies, sea 13; the option and that sea were removed in round 4.)
- `victory_cities`: `[{territory, city}]`, `victory_vp`, the sudden-death threshold (0: none, total domination), and `game_length` (`short`, `middle` or `total`, when the rules name one). Only when victory cities are in play (`scenario_rules.length`, or `scenario_rules.victory_vp` > 0).
- `cities`: `[{territory, city}]`, only with `scenario_rules.city_recruiting`: every city where units may be placed (victory cities and towns; with `home_recruiting` also every home province, not listed). Outside the placing player's home a unit costs `rules.scenario_rules.away_cost` (2).
- `province_values`: `[{territory, value}]` (provinces worth 0 left out) and `home_income_per`, only with `scenario_rules.province_income` (`docs/europe.md`, "Economy (round 5a)").
- `income_scale`, `province_points` (`[{territory, points}]`, every territory) and `home_points`, only with `scenario_rules.income_scale` above 1 (`docs/europe.md`, "Balance round"): provinces pay points, `income_scale` points make one unit and the remainder is carried to the seat's next turn. The carry is not logged; `turn_started.reinforcements` already includes it.
- `fortresses`: `[{territory, name, walls, home_only}]`, only with `scenario_rules.fortresses`. Walls fight as extra defending infantry and take hits first; `battle` events report only real losses, so replays need nothing from this field.
- `unrest`: `[{player, rebels, rise, leader_rise, threshold, armies}]`, only with `scenario_rules.unrest`: the seats with domestic unrest, their rebel seat and the rule's numbers (`docs/europe.md`, "Domestic unrest").
  With `nations.uprisings` the entries come from the scenario's politics block instead, and may add `home_rise` and `invader_rise` (the rise for not holding all home territories, and for the rebels' sympathy nation holding home territory).
- `politics`: only when a `nations` rule option is on (phase 5b, `docs/europe.md`, "Nations (phase 5b)"), with the parts whose rule is on:
  - `resistance`: `[{territory, score, sympathy, rebels, armies}]`, `rebel_sympathy` (per seat, a rebel seat's nation or null), `near_factor`, `join_fraction` (`nations.uprisings`);
  - `relations`: `[{from, to, beta}]`, the non-zero historical β offsets (`nations.relations: historical`);
  - `subsidisers` (seats) and `subsidy_share` (`nations.subsidies`);
  - `decay`: `[{player, penalty, cost}]` (`nations.decay`);
  - `defeat_reform`: `[{player, capital, army_drop, income, militia, cost}]` (`nations.defeat_reform`);
  - `treaties`: `[{players: [a, b], rounds}]`, pairs at peace through round `rounds` (`nations.treaties`, balance round: no attack, march or landing on each other's territory; no events).
  - Diplomacy round: `subsidies_general` (true), `passive: [{player, against, rise}]` (`nations.passive_unrest`), `break_unrest` and `break_beta` (`nations.breakable`), `trade_income`, `trade_max` and `offer_rounds` (`nations.diplomacy`). Second diplomacy round: `access_stay` (true), `guest_unrest` and `guest_beta` (`nations.access_stay`, standing access). Rules round 3: the rules in the header carry `nations.counter_offers`, `overstay_host_unrest`, `access_end_choice` and `marshals.rookies`, `rookie_turns`, `level_wins`, `level_after_turn`; `marshal_names` are the scenario's (rookies are named by `marshal_rookie`). With `nations.breakable` the `unrest` list above also has the quiet tracks (rise 0) of the majors without a track of their own.
  Rebel seats of the politics block are marked `"rebels": true` in `nations` like the unrest rebels.

The `result` line's `placements` leave minor powers out (major seats only), and a conquest means one major power is left. Logs without these fields are read as before.

### `action`

Each line is one decision by one player, together with all of its consequences.

```json
{"type":"action","seq":17,"turn":3,"round":1,"player":0,"phase":"attack",
 "action":{"kind":"blitz","from":4,"to":7},
 "events":[
   {"kind":"battle","from":4,"to":7,"attacker_losses":2,"defender_losses":3,"rolls":3},
   {"kind":"conquered","player":0,"from":4,"to":7,"previous_owner":1}
 ],
 "decision":{ "...": "optional, see below" }}
```

- `seq` counts decisions from 0.
- `turn` counts player-turns from 1. Setup decisions use turn 0.
- `round` is the number of times play has passed the first seat. Setup is round 0.
- `phase` is the phase in which the decision was made. One of: `setup_place`, `reinforce`, `attack`, `occupy`, `forced_trade`, `place_after_trade`, `fortify`, `join`, `battle` (battle ruleset), `respond` (diplomacy: an offer waits for its answer), `access_end` (rules round 3: a guest army whose access ended must leave or stay).
- `player` is the acting seat: the current player, except in `respond`, where it is the responder to the pending offer (or, answering a counter, the proposer; the turn stays the proposer's), and in `access_end`, where it is the owner of the guest army deciding.

#### Action kinds (`action.kind`)

| kind | fields | meaning |
|---|---|---|
| `place` | `territory`, `count` | place armies from the pool |
| `trade_cards` | `cards` ([3] hand indices) | trade a set for armies |
| `attack` | `from`, `to`, `dice` | a single roll |
| `blitz` | `from`, `to` | roll until the attacker has 1 army left or the defender has none |
| `end_attack` | | move on to fortify |
| `occupy` | `count` | armies to move into a conquered territory |
| `fortify` | `from`, `to`, `count` | one fortify move, which ends the turn |
| `end_turn` | | end the turn without fortifying |
| `march_army` | `marshal`, `to` | marshal ruleset: move an army to an adjacent territory, or attack it with the whole army. With standing access (`nations.access_stay`) a march into the land of a power that granted access is a move too: the army stands there as a **guest** (`army_moved`; the territory keeps its owner, and its `armies` count includes the guest's units) |
| `level_up` | `marshal`, `skill` | marshal ruleset: spend a level on `movement` or `supply` |
| `join_battle` | `marshal` | battle ruleset, phase `join`: commit one of the attacker's armies within reach to the declared battle |
| `continue_battle` | | battle ruleset: fight another round of the current army battle (phase `battle`); in phase `join`, start the battle |
| `retreat_battle` | | battle ruleset: retreat from the current army battle |
| `raise` | `territory`, `unit` (`infantry`/`cavalry`/`artillery`), `count` | unit types: buy units of a type from the pool (`count * cost` points) |
| `occupy_units` | `units` ([infantry, cavalry, artillery]) | unit types: occupy with this mix of the attacking garrison |
| `fortify_units` | `from`, `to`, `units` ([infantry, cavalry, artillery]) | unit types: fortify with this mix of garrison units |
| `reform` | | scenario: pay the seat's reform cost from the pool to end its income penalty (from its next turn) |
| `appease` | `amount` | scenario, `scenario_rules.unrest`: pay `amount` from the pool to lower the seat's unrest by as much (reinforce phase) |
| `subsidy` | `to`, `amount` | scenario, `nations.subsidies` (with `nations.subsidies_general`: any major power, any amount up to its pool): a subsidiser pays `amount` from its pool to the major power `to` (at most `subsidy_share` of its turn's income per turn); `to` receives it at the start of its next turn |
| `bank` | | treasury (`treasury.enabled`): end placement and keep the rest of the pool for later turns |
| `offer` | `to`, `deal` (`peace`/`access`/`trade`), `rounds`, `payment` | diplomacy (`nations.diplomacy`; reinforce, place-after-trade or attack phase): offer the major power `to` a treaty for `rounds` rounds with `payment` points from the pool as a sweetener. The game enters phase `respond`, where `to` acts next |
| `respond` | `from`, `accept` | phase `respond`, by the responder: accept or reject the offer of `from`; then the proposer's turn goes on in the phase it was in. Answering a counter (rules round 3), the proposer acts and `from` is the responder who countered |
| `counter` | `from`, `deal`, `rounds`, `payment` | rules round 3 (`nations.counter_offers`), phase `respond`, by the responder: answer `from`'s offer with other terms (`payment` from `from`'s pool to the responder); once per offer. The phase stays `respond` with `from` acting (`respond {from: responder}`) |
| `access_end` | `marshal`, `stay` | rules round 3 (`nations.access_end_choice`), phase `access_end`, by the guest army's owner: leave for the nearest own territory (`stay: false`, an `army_expelled` follows), or stay regardless (`stay: true`: `treaty_broken` then `stayed_regardless`) |
| `break_treaty` | `with` | breakable treaties (`nations.breakable`, attack phase): end every treaty with `with` at once, at a cost in unrest and friendliness; attacks on `with` are legal afterwards |
| `march_through` | `marshal`, `via`, `to` | military access (`nations.diplomacy`): march an army through `via` (land of a power that granted access) to `to`, a neighbour of `via`: a move into own land or an attack, as `march_army`; it uses two marches and never stops in `via` (`army_moved` goes straight from the army's territory to `to`). With standing access `to` may also be access land (the army ends there as a guest) |

#### Event kinds (`events[].kind`)

To rebuild the board, apply events in order, starting from `setup`. A viewer needs no game rules to do this.

| kind | fields | state change |
|---|---|---|
| `placed` | `player`, `territory`, `count`, `source` (`"pool"`, `"card_bonus"`) | `armies[territory] += count` |
| `battle` | `from`, `to`, `attacker_losses`, `defender_losses`, `rolls`, `landing?` | `armies[from] -= attacker_losses; armies[to] -= defender_losses`. With `landing: true` (a round of a landing, `from` = `to`) the attacker's losses are the landing party's at sea: only `armies[to] -= defender_losses`. Optional `phases` (army battle rounds with unit types, logs from 2026-12-05 on; for showing dice, no state change): one entry per combat phase fought, `{phase: "salvo"/"ranged"/"melee", attacker, defender}`, each side `{dice, hits, lost, walls?}`: `dice` rolled and `hits` scored by firing type `[infantry, cavalry, artillery, marshal]` (marshal: the lead's bonus dice, `marshals.battle_dice`), `lost` the side's losses in that phase by type over all its armies and the target (so they add up to more than `by_unit` when joined armies lost units, which `army_losses` reports), `walls` hits the defender's walls took. Hits count before the cap that keeps the defender's last unit. Individual die faces are not logged (the dice stream rolls counts) |
| `conquered` | `player`, `from`, `to`, `previous_owner` | `owner[to] = player` (`armies[to]` is 0 at this point) |
| `moved` | `player`, `from`, `to`, `count` | `armies[from] -= count; armies[to] += count` |
| `cards_traded` | `player`, `cards` (list of card objects), `armies` | none on the board (armies go to the pool) |
| `card_drawn` | `player`, `card` | none |
| `eliminated` | `player`, `by`, `cards_taken` | player is out |
| `turn_started` | `player`, `turn`, `round`, `reinforcements`, `treasury?` | informational (`treasury`: points drawn from the treasury, part of `reinforcements`) |
| `banked` | `player`, `amount`, `treasury`, `lost?` | none on the board: the seat banked `amount` (its treasury is now `treasury`; `lost` points over `treasury.cap` are gone) |
| `game_over` | `reason` | informational |
| `army_moved` | `player`, `marshal`, `from`, `to`, `count` | `armies[from] -= count; armies[to] += count` (marshal ruleset: an army's march, or its survivors moving into a territory it conquered) |
| `army_battle` | `attacker`, `defender` (marshal ids or null), `attacker_won` | none; follows the `battle` an army took part in |
| `marshal_victory` | `player`, `marshal`, `no_level?` | none (a level to spend; from the owner's next turn with `marshals.level_after_turn`). `no_level` (rules round 3): this win gave no level (fewer than `marshals.level_wins` wins since the last, or every skill at its maximum) |
| `marshal_rookie` | `player`, `marshal`, `name` | rules round 3 (`marshals.rookies`): the killed marshal's slot gets a new commander `name` with no levels (movement 1, supply 0, no wins); a `marshal_placed` follows in the same action |
| `marshal_level` | `player`, `marshal`, `skill` (`movement`/`supply`), `level` | none |
| `marshal_lost` | `player`, `marshal`, `territory`, optional `fate` (`captured`/`killed`, battle ruleset) | none (its units were already lost in the battle or with the territory) |
| `army_size` | `player`, `marshal`, `units`, `kinds?` | none to totals: after an action (last in its events), an army on the map whose size changed by something other than a march (mustered units, battle losses, attrition, boarding a ship, joins and splits) now has `units` units; `kinds` (unit types) is its composition. Logs from 2026-11-28 (round 5a) on; older readers ignore it |
| `marshal_placed` | `player`, `marshal`, `territory`, `units` | none (a returning marshal, with an empty army; or the initial placement after a placement setup) |
| `army_joined` | `player`, `marshal`, `from`, `to`, `count` | none (battle ruleset: an army committed `count` units from `from` to the battle at `to`; the attacker's by `join_battle`, the defender's by its standing rule when the battle starts) |
| `army_losses` | `player`, `marshal`, `territory`, `count` | `armies[territory] -= count` (battle ruleset: losses of an army that joined a battle from its own territory) |
| `pursuit` | `player`, `territory`, `count`, `pursuit` | `armies[territory] -= count` (battle ruleset: losses of a retreating side, free round plus pursuit; `pursuit` of them from the pursuit dice) |
| `retreat` | `player`, `territory`, `attacker`, `to` | none (battle ruleset: a side retreated from the battle at `territory`; defending armies withdraw to `to` with `army_moved`, attackers stay home) |
| `reinforcements_lost` | `player`, `count` | none (units that could not be mustered anywhere) |
| `reformed` | `player`, `cost`, optional `failed` (true), `reform` (`decay`/`defeat`; absent: the scenario's own reform), `militia` | none (scenario: the reform was bought; the penalty is gone from the next turn's income. With `failed`, a risky reform (`scenario_rules.reform_success`) that didn't take: the points are spent and the penalty stays); a reform after defeat adds `militia` to the pool at once |
| `trade_income` | `player`, `zone`, `amount` | none (scenario: right after `turn_started`, one per trade zone the player controls and has a coast on; already part of `reinforcements`) |
| `appeased` | `player`, `amount`, `level` | the seat's unrest becomes `level` (after `appease`) |
| `unrest` | `player`, `rise`, `level`, optional `leader`, `home`, `invaded`, `passive` (true: which rises counted; `home` and `invaded` with `nations.uprisings`; `passive` with `nations.passive_unrest`: the last turn did nothing against the rival while it led) | the seat's unrest becomes `level` (at the start of its turn, right after `turn_started` and any `trade_income`; `leader`: the extra rise for having the highest income of the major powers) |
| `revolt` | `player`, `rebels`, `territory`, `armies`, `lost` | unrest was at the threshold or above at the end of `player`'s turn (in the `end_turn`/`fortify` action's events): `territory` passes from `player` to the `rebels` seat with `armies` armies (all infantry; `player`'s garrison of `lost` is gone), the rebel seat is alive, and `player`'s unrest is 0. An `eliminated` event (`by` the rebels) follows if it was `player`'s last territory |
| `uprising` | `player`, `rebels`, `territory`, `armies`, `losses`, `taken`, `by_unit?` | `nations.uprisings`, at the end of `player`'s turn (in the `end_turn`/`fortify` action's events): `territory` rose with `armies` partisans. `taken`: `owner[territory] = rebels`, `armies[territory] = armies`, the rebel seat is alive (the garrison of `losses` is gone); otherwise `armies[territory] -= losses` (`by_unit` with unit types). An `eliminated` event follows if it was `player`'s last territory |
| `liberated` | `player`, `territory`, `rebels`, `joined`, `disbanded` | `nations.uprisings`: `player` walked (attack, blitz, march or unload) into `territory` held by `rebels` who side with it. No battle: `owner[territory] = player`, `armies[territory] = joined` (all infantry; `disbanded` went home). A march or unload then continues as a move into an own territory (its usual events follow); an attack ends here. An `eliminated` event (`by` = `player`) follows if the rebels held nothing else |
| `subsidy` | `player`, `to`, `amount` | none (`nations.subsidies`: paid from `player`'s pool) |
| `subsidy_received` | `player`, `amount` | none (right after `turn_started`, on top of its `reinforcements`; includes payments of accepted offers) |
| `offer_made` | `player`, `to`, `deal`, `rounds`, `payment` | none (diplomacy: the phase is now `respond`, with `to` acting) |
| `offer_answered` | `player` (the responder), `from`, `deal`, `accepted`, optional `until`, `payment`, `counter?` | none on the board. `accepted`: the treaty between `from` and `player` holds through round `until` (both at peace; with `access` each may march through the other's land; with `trade` each gains `trade_income` a turn), and `payment` left `from`'s pool for `player`, received at its next turn. `counter` (rules round 3): `player` is the original proposer answering `from`'s counter, and `payment` left `player`'s pool for `from` |
| `offer_countered` | `player` (the responder), `to` (the proposer), `deal`, `rounds`, `payment` | none (rules round 3: the pending offer now has these terms; the phase stays `respond` with `to` acting) |
| `access_lost` | `player`, `host`, `marshal`, `territory` | none (rules round 3, `nations.access_end_choice`: `player`'s guest army in `host`'s `territory` lost its access; at a turn start or in the action that broke the treaty. The phase becomes `access_end` with `player` acting) |
| `stayed_regardless` | `player`, `host`, `marshal`, `territory`, `attacker_losses`, `defender_losses`, `won` | rules round 3: the guest army fought the other units on `territory` to the end (losses by type `[infantry, cavalry, artillery]`): `armies[territory] -= total(attacker_losses) + total(defender_losses)`. `won`: `territory` passes to `player`, held by the army's survivors (`marshal_lost` for the host's marshals there); else the army is gone (`marshal_lost`). A `treaty_broken` by `player` comes first |
| `army_expelled` | `player`, `marshal`, `from`, `to?`, `count`, `units?` | standing access: a guest army had to leave `from` (its access ended, or its nation is out): `armies[from] -= count`; with `to` (the nearest territory of its own) `armies[to] += count` and the marshal stands there; without `to` the army is disbanded (a `marshal_lost` follows unless its nation is eliminated). At a turn start, or in the action that broke the treaty |
| `overstay` | `player`, `host`, `marshal`, `territory`, `unrest`, `level`, `beta?` | standing access, at the end of `player`'s turn (in its `end_turn`/`fortify` action): its guest army stands at or over the forage limit of `host`'s `territory` with no enemy of either nearby. `player`'s unrest becomes `level` (it rose by `unrest`); with `host_unrest` (rules round 3, `nations.overstay_host_unrest`) it is `host`'s unrest instead; `beta` (over the limit): friendliness `host` lost toward `player` for good. Nothing changes on the board |
| `treaty_broken` | `player`, `with`, `kinds`, `unrest`, `level` | the seat's unrest becomes `level` (it rose by `unrest`); every treaty between `player` and `with` (`kinds`) is over |
| `reform_unlocked` | `player`, `reason` (`capital`/`defeat`) | none (`nations.defeat_reform`: at the start of `player`'s turn its reform after defeat became available: its capital is lost, or its armies fell to `army_drop` of their start) |
| `attrition` | `player`, `territory`, `count` | `armies[territory] -= count` (forage ruleset). Where it appears depends on `rules.forage.attrition_timing`: `start_of_turn` (default) in the action that ended the previous turn, just before that player's `turn_started`; `end_of_turn` in the player's own `fortify`/`end_turn` action, before the card draw; `end_of_round` in the last seat's ending action, for every living player in seat order, before the next round's `turn_started` |

**Unit types** (`rules.units.enabled`, step 4 of the Napoleonic ruleset). Every unit is infantry, cavalry or artillery; a composition is written `[infantry, cavalry, artillery]`. Totals (`armies[t]`, counts in events) still count every unit and change exactly as in the table above; optional fields give the types, so a reader that ignores them sees the same board. To track types, keep per-territory compositions (all infantry at `setup`, or the `setup` line's `cavalry` and `artillery` arrays) and apply:

| event | field | change by type |
|---|---|---|
| `placed` | `unit` (absent: infantry) | `count` units of that type on `territory` |
| `battle` | `by_unit: {attacker, defender}` | `attacker` off `from`, `defender` off `to` |
| `moved` | `units` | off `from`, onto `to` |
| `army_moved` | `units` | off `from`, onto `to`; also the army's whole composition after the move |
| `army_losses`, `pursuit`, `attrition`, `uprising` (not `taken`) | `by_unit` | off `territory` |
| `loaded` | `units` (logs from 2026-11-28 on) | off `from` (the cargo itself stays an untyped count) |

With unit types on, these events always carry their typed field. The `marshals` snapshot gives each army's `cavalry` and `artillery` (left out when 0; the rest of `units` is infantry), and `turn_end` adds `units`: each player's units by type. `battle.rolls` counts the combat phases fought (opening salvo, ranged, melee). Naval cargo stays untyped (units loaded become plain counts and land as infantry); the Napoleonic rulesets are not meant for naval maps yet.

A card object looks like `{"territory": 12, "kind": "infantry"}`. `kind` is one of `infantry`, `cavalry`, `artillery` or `wild`, and a wild card has `"territory": null`.

#### Clarifications

- **`turn_started`** is attached to the action that ended the previous turn (the `fortify`/`end_turn`, or the last setup placement). Turn 1 under `deal_and_random_place` has no `turn_started` event, because it begins before the first logged action.
- **Forced occupation:** when the number of armies to move in is forced (minimum equals maximum), the engine moves them itself. The `moved` event then sits inside the `attack`/`blitz` action and no `occupy` action follows. The same happens when a conquest ends the game.
- **`eliminated.cards_taken`** is a count. The cards themselves can be followed through `card_drawn`.
- **Hand order** (needed to interpret `trade_cards.cards` indices): cards are kept in the order received. `card_drawn` appends, and an elimination appends the victim's hand in its order. A trade removes the three indexed cards and keeps the others in order.
- **`round`** goes up whenever play passes from a seat to an equal or lower seat number. That still holds after seat 0 is eliminated.
- **The last `turn_end`:** one is written after the game-ending action, followed by `result`.
- **Chosen candidate:** `candidates[0]` is the action taken, unless `decision.chosen` gives another index.
- **`turn_end.income`** is 0 for eliminated players.
- **`turn_end.income_carry`** (scaled province income only): each seat's points carried to its next income; `turn_end.income` already counts them, so a replay that recomputes income takes the carry from here.
- **Paths:** `map_file` is relative to the repository root.

#### `decision` (optional)

This is the agent's explanation of the decision. Every field is optional.

```json
{"agent":"greedy#0",
 "summary":"Blitz Redbank from Greyford: P(win)=0.83, completes Westmarch (+3)",
 "candidates":[
   {"action":{"kind":"blitz","from":5,"to":7},"score":2.49,"note":"P(win)=0.83, region bonus"},
   {"action":{"kind":"end_attack"},"score":0.0}
 ],
 "plan":{ "label":"Take Westmarch", "children":[ { "label":"...", "children":[] } ] },
 "stats":{"time_us":120,"nodes":0}}
```

- `candidates` is sorted best first.
- `plan` is a tree of `{label, detail?, children?}` nodes, optionally with `player`, `turn`, `visits` and `value`. Future search agents will use it for theatres, operations and search trees.
- `stats` holds free-form numbers.

### `turn_end`

This line holds per-player summary stats, so charts can be drawn without replaying the game.

```json
{"type":"turn_end","turn":3,"round":1,"player":0,
 "territories":[10,8,7],"armies":[34,22,19],"cards":[2,1,0],"income":[5,3,3],"alive":[true,true,true]}
```

Arrays are indexed by seat. `income` is the reinforcement each player would get at the start of their next turn, not counting cards. With the treasury rule on, `treasury` (optional) gives each seat's banked points.

#### `attitudes` (optional)

Only in games where some seat has an attitude role (docs/attitudes.md); logs without it read as before. The header's `players[].config` then has an `attitude` object for those seats: `{"role":"ai","personality":{...}}` or `{"role":"human","difficulty":"easy"}`.

```json
"attitudes":{"beta":[[0,-0.12,0.05],[0,0,0],[0.3,-0.2,0]],"p_win":[0.41,0.33,0.26],
  "incidents":[{"turn":3,"from":0,"to":2,"delta":-0.087,"kind":"bonus","region":"Westmarch","text":"broke its Westmarch bonus"},
               {"turn":3,"from":0,"to":1,"delta":0.012,"kind":"help","victims":[2],"text":"hit P2"}]}
```

- `beta[i][j]`: seat i's attitude toward seat j at the end of the turn (positive friendly, negative hostile). Rows of seats without attitudes (humans, plain agents) are 0.
- `p_win[p]`: P(win) from the learned evaluation at the start of the turn (0 for eliminated players).
- `incidents`: what moved an attitude during the turn, each at least 0.003 in P(win). `from` acted, `to` is the seat whose attitude it moves, `delta` is the change in `to`'s P(win) (negative is harm). `kind` is `bonus` (broke a region bonus, with `region`), `took` (took a territory, with `territory`), `attacked` (an attack without a conquest), `help` (hit someone else, listed in `victims`, which raised `to`'s P(win)) or `retook` (`to` took back a territory `from` had taken; half that harm is forgiven). `text` says what `from` did, as `to` would put it; incidents are only logged toward seats with attitudes.

### Naval games (version 2)

Games on a map with sea zones (see `docs/rules-naval.md`) write `"version": 2, "ruleset": "naval"` in the header. Everything above still applies; version 2 adds:

- **Map file:** optional `seas` (`[{"id", "name", "x", "y"}]`, ids from 0, a separate id space from territories), `coasts` (`[[territory, sea], ...]`) and `sea_adjacency` (`[[sea, sea], ...]`).
- **Action kinds:** `build` (`zone`, `ship_kind`: `"fleet"` or `"transport"`), `load` (`ship`, `from`, `count`), `move_ship` (`ship`, `to`: a sea), `unload` (`ship`, `to`: a territory).
- **Phase 4 action kinds** (naval play under the Napoleonic rules, logs from 2026-11-29 on): `load_units` (`ship`, `from`, `units`: [infantry, cavalry, artillery]), `embark` (`marshal`, `ship`: a marshal boards his army onto the empty transports of `ship`'s group), `move_group` (`ship`, `to`: the whole group of `ship` sails one sea), `join_group` (`ship`, `into`), `split_ship` (`ship`), `unload_group` (`ship`, `to`: every loaded transport of the group lands at once). `unload` of an army's transport lands the whole army.
- **Events.** Ships are identified by `ship` ids, which are never reused.

| kind | fields | state change |
|---|---|---|
| `ship_built` | `player`, `ship`, `ship_kind`, `zone` | new ship, empty, in `zone` |
| `loaded` | `player`, `ship`, `from`, `count`, `units?` | `armies[from] -= count`; cargo `+= count` |
| `ship_moved` | `player`, `ship`, `from`, `to` (seas) | ship's zone = `to` |
| `naval_battle` | `zone`, `attacker`, `defender`, `attacker_losses`, `defender_losses`, `rounds` | none (summary; each lost ship has a `ship_sunk`) |
| `ship_sunk` | `ship`, `owner`, `zone`, `cargo` | ship and its cargo removed |
| `unloaded` | `player`, `ship`, `to`, `count`, `units?` | `armies[to] += count`; cargo `-= count` (under the garrison cap the rest stays aboard; older logs always unload all) |
| `cargo_changed` | `ship`, `count`, `units?` | cargo = `count` (a partial unload's rest, or landing survivors going back aboard) |
| `ship_grouped` | `player`, `ship`, `group` | none (ship `ship` is now in group `group`) |
| `embarked` | `player`, `marshal`, `from`, `ships`, `count`, `units?` | none to totals (each ship has its own `loaded`): the marshal leaves the map, at sea with his army of `count` |
| `army_landed` | `player`, `marshal`, `to`, `count`, `units?` | none to totals (`unloaded` or `landing_ended` counted them): the marshal stands on `to` with `count` units |
| `marshal_lost_at_sea` | `player`, `marshal`, `zone` | none (his last transport was sunk; he returns later like a captured marshal) |
| `landing_started` | `player`, `to`, `zone`, `ships`, `marshals?`, `count`, `units?`, `previous_owner` | cargo of `ships` = 0: the landing party (`count` units) is at sea until `landing_ended`; the battle's events follow (`battle` with `landing: true`, `army_joined`, `pursuit`, ...) |
| `landing_ended` | `player`, `to`, `conquered`, `landed`, `units?` | if `conquered` (after `conquered`): `armies[to] = landed`; landed armies follow as `army_landed`, survivors without room as `cargo_changed` |
| `landed` | `player`, `ship`, `to`, `count`, `attacker_losses`, `defender_losses`, `rolls`, `conquered`, `previous_owner` | cargo = 0; `armies[to] -= defender_losses`; if `conquered`: `owner[to] = player`, `armies[to] = count - attacker_losses` |

- **`turn_end.armies`** includes armies aboard ships.
- An elimination writes a `ship_sunk` for each of the eliminated player's ships, after `eliminated`.

### Battle rules round (2026-12-05, branch `battles`)

Rule options (`header.rules`; `docs/europe.md`, "Battle rules"). No new action or event kinds; what changes is how existing lines read:

- **`battles.garrison`** (garrison battles): a garrison attack opens an army battle. The legal-action list offers `blitz` for it (`attack`, any dice, is accepted as the same). The `blitz` line holds the first round (or nothing, if a `join` phase follows: `join_battle` / `continue_battle` lines as for an army attack); later rounds are `continue_battle` lines, a retreat a `retreat_battle` line. Each round's `battle` event has `from` = the garrison's territory, and `attacker_losses` / `by_unit.attacker` are the garrison's losses there (joined armies' losses come as `army_losses`). An attacker's retreat writes `pursuit` on `from` for the garrison's losses; the end writes `army_battle` (`attacker` null unless an army joined: then the first joined army) and, on a win, `conquered` followed by the garrison's `moved` (at once or after an `occupy` line). A garrison that attacked and didn't conquer can't attack or move again that turn.
- **`naval.squadrons`** (one naval unit type): only `fleet` ships exist (`ship_kind: "fleet"`; a scenario's starting transports are left out). Fleets take cargo (`loaded`, `embarked`, `cargo_changed`, `unloaded`, `landing_started` name fleet ids), and a sunk fleet's `ship_sunk.cargo` is lost with it. `naval.squadron_capacity` is the cargo per fleet.
- **`units.infantry_attack`, `units.supported_attack`, `units.marshal_die`**: combat values only; the events are unchanged (the marshal die's hits are part of the melee phase's `battle` losses).

### `result`

```json
{"type":"result","reason":"conquest","winner":0,"placements":[0,2,1],"turns":187,"rounds":63}
```

- `reason` is `conquest`, `turn_limit` or `victory` (victory cities: a major power held the sudden-death VP at the end of a round; `winner` is set, and placements go by VP, then territories, then armies).
- `placements` lists seats from first place to last (major powers only in a scenario game).
- `winner` is null if the game ended at the turn limit.
