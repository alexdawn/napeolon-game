# Naval ruleset (draft v0)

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
