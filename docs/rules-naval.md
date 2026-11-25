# Naval ruleset (v0)

## Implemented (engine v0)

The engine implements the rules below as a **superset of Risk**: a map without seas plays exactly as before (checked against logs from the previous build), and agents that know nothing about ships keep working. Where this differs from the original draft (kept further down), the implementation wins:

- **Map format:** sea zones are optional `seas`, `coasts` (`[territory, sea]`) and `sea_adjacency` (`[sea, sea]`) lists. They have their own id space (`SeaId`), so territory ids and everything indexed by them are unchanged. The validator checks connectivity over land, coast and sea edges together; a territory may be an island with coasts only.
- **Rules config:** `RulesConfig.naval` (`fleet_cost` 3, `transport_cost` 2, `transport_capacity` 2, `ship_moves` 2, `fleet_hit` 4). It is left out of serialised configs when default.
- **Building:** `Build { zone, ship_kind }` spends reinforcement points in the reinforce phase (also after a forced trade, so card armies can buy ships). The sea must touch a territory the player owns and hold no enemy fleets. Ships can't move in the turn they are built. Building a fleet in a sea with unescorted enemy transports sinks them.
- **Naval actions happen in the attack phase,** in any order with land attacks (the draft had separate load / move / combat / unload phases). Combined assaults need no special rule.
  - `Load { ship, from, count }`: a transport that hasn't moved this turn (a freshly built one may load) takes armies from an owned coast, leaving one behind.
  - `MoveShip { ship, to }`: one sea per action, up to 2 per turn. Transports can't enter a sea holding enemy fleets; clear it with fleets first (there is no escorted passage).
  - `Unload { ship, to }`: all the cargo, onto any coast of the ship's sea, but not in the turn it was loaded. Onto a friendly territory it is a move. Onto an enemy one it is an amphibious assault: a blitz with every landed army, no retreat, and the survivors of a win all move in (no occupy choice). It earns a card like any conquest.
- **Naval combat** happens as soon as a fleet enters a sea holding enemy ships, against each enemy with fleets there in seat order, fought to the end (no withdrawal). Each round every fleet rolls a die and hits on 4+. The attacker loses the fleets with the fewest moves left first. Afterwards the side with no fleets left loses its transports and their cargo. Both sides can be wiped out, and then transports survive. A fleet that meets enemy fleets stops; sinking unescorted transports doesn't stop it.
- **Cargo counts as armies** in player stats and turn-limit adjudication. An eliminated player's ships are removed.
- **No reaction moves:** only the current player acts (strict turn order).
- `NavalOdds` gives the exact P(win) and P(both wiped out) of a fleet battle.
- **Logs:** a game on a map with seas writes header `"version": 2, "ruleset": "naval"` and the new events in `docs/log-format.md`.
- **Test map:** `maps/twin-seas-naval.json`. The Southern Isles and the Far East are island groups reachable only by sea, with six sea zones from the Western Ocean to the Northern Gulf.

**Greedy naval heuristics (v0, `crates/ai/src/greedy_naval.rs`).** Ships are priced in greedy's own score units, so they compete directly with armies:
- *Plan value* of transports in a sea: the best enemy coast with no land neighbour of ours, `discount^L × survival × (P(win) × value − losses)`. `L` is the number of turns to the landing, and the defenders grow by `defender_growth` per turn. `survival` comes from exact fleet odds against enemy fleets that can reach the sea next turn. Plans below `attack_threshold` are worth 0.
- *Build or place:* a build scores the best placement of the remaining pool plus the ship's marginal plan value, minus `loss_cost` per point spent. Placing scores as before with the full pool.
- *Lumpiness:* one 2-army transport rarely reaches the threshold where three would. So a transport build scores the best average gain over buying k = 1, 2, …, and a load is credited with its share of loading everything the sea's transports can take. Transports in one sea plan as a group, because separate landings on one coast wear the defenders down in turn.
- *Moves:* a loaded transport only moves to a sea closer to its group's target. Without that rule, ships leaving a group one at a time turned back to rejoin it, and 92% of loaded moves were reversals.
- *Commitments (operations):* when greedy loads or sails a transport, `act` commits every loaded transport in that sea to the group's current target (`GreedyAgent::commits`: ship, target, turn).
  - A committed target scores `commit_bonus` (0.25) more, and stays eligible down to `attack_threshold - commit_slack` (0.1), both for planning and for the landing itself. That's the hysteresis.
  - It's planned with the cargo of every ship committed to it, wherever they are, so split groups converge instead of each giving up alone.
  - A commitment ends when the ship lands or is lost, when we take the target, or after `commit_turns` (4) of its owner's turns.
  - `act` decides before it updates the memory, so `choose` (as used by MCTS, which never acts) plays the same move from the same memory. As a search policy it plans without memory.
- Investment decisions (build, stage, load, empty moves) only count targets with no land neighbour of ours. Loaded transports may land on any enemy coast.
- Options: `naval` (default true), `naval_weight`, `naval_discount` (0.75), `defender_growth` (1), `commit_bonus`, `commit_slack`, `commit_turns`. They are left out of serialised configs when default, so land-map logs are unchanged (golden test passes).

`tools/naval_stats.py` reports the invasion funnel and churn per agent. On twin-seas-naval, 40 games of 2 `greedy` vs 2 `greedy:naval=false`:

| version | score vs naval=false | transports built / seat-game | landings (won) | home unloads | loaded-move reversals (same turn / next turn) |
|---|---|---|---|---|---|
| per-ship plans | 0.325 | 137 | 628 (491) | 1,783 | n/a |
| group plans, lumpy builds/loads | 0.471 | 17 | 1,925 (616) | 1,813 | 92% |
| v6: + move towards group target | 0.492 ± .041 | 11 | 1,378 (566) | 4,134 | 8% (6 / 90 of 1,206) |
| v7: + commitments (bonus, slack, expiry) | 0.475 ± .040 | 11 | 1,189 (626) | 2,959 | 9% (3 / 138 of 1,645) |
| v8: + loaded groups may land on any coast | 0.454 ± .040 | 12 | 1,688 (818) | 5,002 | 9% (3 / 195 of 2,180) |
| **v9: + plan with the whole operation's cargo** | 0.479 ± .041 | 12 | 2,745 (1,135) | 2,597 | 14% (14 / 532 of 3,962) |
| v9, `commit_bonus=0.5` | 0.496 ± .042 | 13 | 3,434 (1,363) | 3,876 | 32% (12 / 2,129 of 6,592) |
| v9, `commit_bonus=0,commit_slack=0` | 0.492 ± .041 | 11 | 2,205 (1,047) | 3,102 | 15% (30 / 477 of 3,265) |

What the commitments did (v6 → v9):
- **Home unloads fell by 37%** (4,134 → 2,597), and **landings doubled** (1,378 → 2,745; wins 566 → 1,135).
- A debug trace found the main cause of home unloads: ships committed to one target drifted into different seas, and each then planned alone with 2 armies, fell below the threshold and went home. Pooling the operation's cargo fixed most of it. Raising `defender_growth` (2 or 4) didn't help, and neither did letting loaded groups land by land-reachable coasts on its own (v8).
- Almost all remaining home unloads happen the turn after loading.
- Reversals rose with the extra sailing (14% of loaded moves, nearly all next-turn), mostly ships converging on an operation and re-targeting when one ends. A bigger `commit_bonus` makes this much worse. `commit_turns=8` changed nothing: commitments end by landing or becoming invalid well before they expire.

**It still doesn't pay:** every variant is within noise of `naval=false` (0.45–0.50 ± 0.04), and 38 of 40 games hit the turn limit either way. On twin-seas-naval, sea power doesn't decide games for greedy, so this map measures mechanics, not strength.

**Next:**
- A map where sea power decides games (an archipelago generator) to measure strength.
- Commit the *loading* decision to the operation too: today loads are scored per sea, and the operation forms after the fact.
- Count reversals per operation, so legitimate convergence isn't counted as churn.

**Viewer:** naval logs replay in the viewer (`viewer/README.md`, "Naval games"): sea zones, coast links and sea lanes on the map, per-owner ship badges with cargo, ship moves and landings in the turn trail, and action-log text for every naval action and event. Demo games are in `viewer/samples/naval-*.jsonl`.

**Not done yet:** naval move filtering for MCTS (it sees naval actions unfiltered, through rollouts that now use greedy's naval play), the archipelago generator, and sea zones for the real-geography maps.

---

# Original draft

A minimal extension of the Risk rules that makes **multi-turn commitment** unavoidable. An invasion has to be bought, loaded, sailed and landed over several turns, and the enemy can see it coming and react. This is the setting where AIs typically shuffle transports back and forth (see plan.md). Everything else stays as close to the current rules as possible, so results remain comparable.

Design goals:
- The smallest set of rules that forces a plan lasting 2 or more turns: no ships means no reaching islands.
- Everything visible (no fog of war).
- Naval combat simple enough for an exact Markov odds table, like land battles.
- The ruleset sits behind the same engine/agent interfaces, which forces the generic `Rules` interface the plan asks for.

## Map additions

- **Sea zones**: a new node kind (`"kind": "sea"`). They can't be owned, give no income, and hold ships only.
- **Edge kinds:**
  - **land–land**: armies attack and fortify across them, as now.
  - **land–sea (coast)**: armies load and unload across them; ships are built next to coastal territories.
  - **sea–sea**: ships move along them.
- **Straits:** existing land–land "sea lanes" (e.g. Dover, Akashi, Menai) can stay as land edges. They are short crossings armies make without ships. Longer crossings (e.g. Orkney–Shetland, Hawaii–California) become sea zones, so they need transports.
- **Ports** (optional, off by default): if enabled, ships can only be built next to territories marked `"port": true`.

Suggested map format change (backwards compatible): territories gain an optional `"kind"` (default `"land"`), and the engine derives edge kinds from the endpoints' kinds.

## Units

| Unit | Where | Cost | Combat | Moves | Notes |
|---|---|---|---|---|---|
| Army | land | 1 (as now) | Risk dice | land edges (attack/fortify) | unchanged |
| Fleet | sea | 3 | 1 die per fleet, hits on 4+ (attacking and defending) | up to 2 sea zones | escorts and intercepts |
| Transport | sea | 2 | none | up to 2 sea zones | carries up to 2 armies; sunk if left alone with enemy fleets |

Ships are individual units with ids, which logs, viewer trails and commitment metrics need. Armies stay as counts.

## Turn structure

The Risk phases plus three naval steps. New parts are in **bold**.

1. **Reinforce**: income (territories, regions, cards) is spent as before. Each army costs 1. **A fleet costs 3 and a transport 2, placed in a sea zone next to an owned coastal territory.** Ships built this turn **cannot move until next turn**. This is what forces the first turn of commitment.
2. **Load**: a transport in a sea zone next to an owned coastal territory may take armies from it, leaving at least 1 behind. Loading is only allowed before the transport moves.
3. **Naval move**: each ship moves up to 2 sea zones. A ship entering a zone with enemy fleets must stop there. Transports may only move through zones free of enemy fleets, unless escorted by fleets moving with them.
4. **Naval combat**: in every zone holding ships of two or more players (with the mover attacking):
   - Each round, every fleet rolls one die and hits on 4+.
   - Losses: the defender removes fleets first and transports last; the attacker also chooses.
   - Repeat until one side has no fleets, or the attacker withdraws, a decision between rounds (optional rule, off by default).
   - Transports with no fleet protection left are sunk, with their cargo.
5. **Unload / amphibious assault**: a transport that has moved may unload all its armies into one adjacent coastal territory.
   - **Friendly territory:** the armies just move in.
   - **Enemy territory:** a normal Risk battle, using the landed armies as attackers. They can't retreat to the ship, and the leave-one-behind rule doesn't apply.
   - **Combined assault:** in the same turn, armies from adjacent land territories may also attack that territory.
6. **Attack**: as now (land edges only).
7. **Fortify**: as now. There is no fortifying by sea, which needs a transport and takes the normal phases.

Cards, eliminations, the turn limit and victory are unchanged. Ships belonging to an eliminated player are removed.

## Why this forces multi-turn plans

- **Turn N:** buy the transport, plus fleets for escort.
- **Turn N+1:** load and sail. If the target is more than 2 zones away, sail on and land in turn N+2.
- In between, the enemy sees the transport and can reinforce the target, or intercept with fleets.

A transport abandoned halfway, or loaded and unloaded without landing, is directly measurable waste.

## AI behaviour metrics this enables

- **Transport churn:** a loaded transport moving away from its last-declared target, and reversals of direction within N turns. This is the flip-flop metric.
- **Idle shipping:** ship-turns with neither movement nor purpose (no cargo, no escort role).
- **Invasion funnel:** transports built → loaded → landed → landings successful, and turns from build to landing.
- **Interceptions:** transports sunk in transit, and fleets lost escorting.

## Battle odds

- **Naval combat:** state is (attacker fleets, defender fleets), and each round's hits follow a binomial distribution (p = 1/2 per fleet). That's the same absorbing-chain/DP approach as `BattleOdds`, so build a `NavalOdds` table.
- **Transports:** they don't change the fleet battle. The outcome decides whether they survive: either the side has a fleet left, or all its transports are sunk.
- **Amphibious assaults** use the existing land tables.

## Engine and interface changes it forces

- **Unit model:** per-territory army counts stay. Add a `Vec<Ship { id, owner, kind, zone, cargo, moved }>` (or per-zone stacks).
- **Phases and actions:** new phases `Load`, `NavalMove`, `NavalCombat` (only if withdrawal is enabled) and `Unload`. New actions:
  - `Build { zone, kind }`
  - `Load { ship, from, count }`
  - `MoveShip { ship, path }`
  - `Unload { ship, to }`
  - `EndNaval`
- **Generic `Rules` trait:** the naval ruleset is a second implementation, so the agent and arena code must stop assuming Risk's `GameState`. This is the step the plan's architecture already calls for.
- **Log format** (version 2): new event kinds `ship_built`, `loaded`, `ship_moved` (path), `naval_battle`, `ship_sunk` and `unloaded`, plus sea zones in the map file. Viewer: ship icons in sea zones, and route arrows in the turn trail.
- **Agents:**
  - `greedy` needs naval heuristics: build when a valuable target can only be reached by sea, escort when enemy fleets are near, land when P(win) is at least the threshold.
  - This is also the natural home for persistent "operation" objects (assemble → embark → transit → land) and the commitment penalties from the plan.

## Test maps

- **Twin Seas Naval:** Twin Seas with 6–8 sea zones, where the Southern Isles and Far East become reachable only by sea.
- **Archipelago generator:** a procedural map of island clusters joined by sea zones, with no land path between clusters. Every win then requires a naval plan.
- **Real-geography maps:** Japan (Kyushu, Shikoku, Sado, Oki and Tsushima need sea zones) and GB (Orkney, Shetland, the Isle of Man if added). The existing long sea lanes become sea zones.

## Open questions

- Should armies be bought individually as now, or should all income become "production points" to keep army and ship costs comparable? The proposal treats 1 army = 1 point.
- Should Risk cards also be redeemable for ships?
- Allow a defender's naval reaction (moving fleets in the opponent's turn)? Not in v0, since it would break strict turn order.
