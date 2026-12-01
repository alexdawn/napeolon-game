# Naval ruleset (v0)

## Implemented (engine v0)

*Under the Napoleonic rules (battles with unit types) naval play has changed since: typed cargo, marshals embarking, ship groups, landings as army battles and the garrison cap on unloading (`docs/europe.md`, "Phase 4"). Below is the classic ruleset, which is unchanged apart from ship groups (`move_group`, `join_group`, `split_ship`, `unload_group`), which every map with seas has.*

The engine implements the rules below as a **superset of Risk**: a map without seas plays exactly as before (checked against logs from the previous build), and agents that know nothing about ships keep working. Where this differs from the original draft (kept further down), the implementation wins:

- **Map format:** sea zones are optional `seas`, `coasts` (`[territory, sea]`) and `sea_adjacency` (`[sea, sea]`) lists. They have their own id space (`SeaId`), so territory ids and everything indexed by them are unchanged. The validator checks connectivity over land, coast and sea edges together; a territory may be an island with coasts only.
- **Rules config:** `RulesConfig.naval` (`fleet_cost` 3, `transport_cost` 1 (2 until 2026-11-27), `transport_capacity` 2, `ship_moves` 2, `fleet_hit` 4). It is left out of serialised configs when default.
- **Upkeep** (`RulesConfig.upkeep`, any map, 0 = off by default): each turn's reinforcements lose one army per `upkeep` armies the player holds (on territories and aboard transports), down to a minimum of 1.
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

### Sea-aware heuristics (2026-11-25)

Before this step, 300+ greedy games on twin-seas-naval had **no sea battles**. Greedy's border security counted only land neighbours, its transports valued only the one landing they planned, and its fleets never attacked defended seas. All of the following is behind `sea_terms` (default on; `greedy:sea_terms=false` is the earlier play, checked identical on the same seeds). It is all zero on maps without seas, so land-map logs are unchanged (golden tests pass).

**Shared analysis (`crates/ai/src/sea.rs`).**
- *Amphibious threat* to a coast:
  - Enemy loaded transports that can reach one of its seas within a turn count their full cargo.
  - Empty enemy transports next to their owner's coast with spare armies count what they could load, at half weight, if they can reach within two turns.
  - Where we have fleets in that sea, the enemy must clear them first, so the cargo is scaled by the chance its fleets in reach win. Without enemy fleets in reach it is blocked entirely.
- *Sea control:* our share of the fleets in the seas next to our coasts.
- *Projection:* the enemy coasts our loaded transports could land on next turn with P(win) ≥ 0.5 against the defence plus one.
- `chain_clear(k, d)`: the exact chance that `k` fleets entering a sea **one after another** sink `d` defenders. The engine fights each entering fleet at once, so a stack can only attack piecemeal. Greedy used to judge an attack by one fleet (plus any already there) against all the defenders, which never passed its threshold.

**Greedy.**
- *Sea-aware border security:* the amphibious threat (× `sea_threat_weight`, 1) is added to the land threat in placement pressure and in fortify targets. A coast facing at least one army of amphibious threat counts as a front for placement and fortify.
- *Threat projection:* a loaded transport group is worth `projection_weight` (0.1) × the values of the best three enemy coasts it could land on next turn at the attack threshold (a fleet in being). This counts:
  - in move scoring, which still moves only towards the group's target when it has one;
  - in loading;
  - in the stranded check, so cargo that threatens coasts stays at sea.

  A group with no target may move to a sea that threatens more coasts, by a margin of 0.15, and only as a ship's first move of the turn.
- *Fleets with a job* (`fleet_jobs`):
  - Attacks on defended seas use `chain_clear` with every fleet that can still reach the sea this turn.
  - Fleets hunt unescorted transports one more move away.
  - They hold seas next to our coasts: half the placement-pressure relief the extra fleet gives those coasts counts for it.
  - They avoid ending turns where stronger enemy fleets can strike (exposure: P(enemy wins) × our fleets' value).
  - Fleet builds use the same holding, exposure, and the best loaded unescorted transport they could catch next turn.
- *Commitments, fixed:*
  - A transport that has already moved this turn steers by its own commitment, not by its current group's target. Groups change as ships move, and their targets with them, so ships shuttled between two seas every turn.
  - Commitments are made with the same `can_unload` as the move logic. A mismatch committed ships to a target behind them, causing 758 reversals in one archipelago game.

**Learned-evaluation features** (`ai::features`, now 28): `sea_threat` (enemy armies that could land on our coasts, over our armies, capped at 1), `sea_control`, and `sea_projection` (coasts our loaded transports threaten, over the map's territories). They're all 0 on land maps and have built-in weight 0 until a refit on naval games.

**Archipelago map** (`arena mapgen --archipelago --islands N --per-island K`, `engine::mapgen::archipelago`):
- Islands sit on a ring around an Inner Sea, with no land path between them.
- Each island is one region (bonus about 0.6 × size), and has an inner sea joined to the Inner Sea and an outer sea on the outer ring.
- A neighbour is one or two moves away along the ring, and the far side two moves through the Inner Sea.
- `maps/archipelago-8x5-1.json` has 8 islands of 5 territories.
- A new setup mode, `"setup": "deal_regions"`, deals whole regions. With 4 players everyone starts owning 2 islands, so every conquest needs ships.

**Metrics:** `tools/naval_stats.py` has a new column, `proj/turn`: the enemy coasts within one turn's sailing of the player's loaded transports, averaged over its turns.

**Results, twin-seas-naval** (2 vs 2, 40 deals = 80 games; score ± se, then draw score, decisive score (n decisive games), turn-limit games):

| matchup | new greedy (sea terms) | old greedy (`sea_terms=false`) |
|---|---|---|
| vs each other | **0.533 ± .029**; draw 0.522; decisive 0.462 (26); 67/80 TL | 0.467 |
| vs `naval=false` | 0.485 ± .030; 0.477; 0.571 (14); 73/80 TL | 0.473 ± .030; 0.467; 0.567 (20); 70/80 TL |
| vs wolf | 0.433 ± .032; 0.462; 0.535 (48); 56/80 TL; wins 24–0 | 0.442 ± .032; 0.454; 0.545 (22); 69/80 TL; wins 11–0 |
| vs hahn | 0.488 ± .029; 0.514; 0.591 (22); 69/80 TL | 0.515 ± .029; 0.535; 0.621 (22); 69/80 TL |

Naval behaviour in the head-to-head:

| | fleets | sea battles | landings (won) | home unloads | ships lost | cargo lost | reversals (same / next turn of loaded moves) | proj/turn |
|---|---|---|---|---|---|---|---|---|
| new | 592 | **127** | 769 (382) | 980 | 952 | 460 | 1 / 9 of 1,051 | **2.29** |
| old | 452 | 0 | 617 (325) | 687 | 811 | 399 | 3 / 3 of 613 | 1.71 |

Ablations (twin-seas-naval against old greedy, 40 deals; before the exposure and prey fixes, fleet jobs scored 0.465):

| terms on | score |
|---|---|
| threat only | 0.515 |
| projection only | 0.494 |
| threat + projection | 0.515 |
| fleet jobs only, after the fixes | 0.523 |
| all | 0.533 |

**Results, archipelago** (8x5, `deal_regions`, 20 deals = 40 games): **every game hits the turn limit in every matchup**, so honest draw scores are 0.500 for all. Placement scores (adjudicated, which penalise spending on ships):

| matchup | new greedy | old greedy |
|---|---|---|
| vs each other | 0.317 | 0.683 |
| vs `naval=false` | 0.204 | 0.237 |
| vs wolf | 0.287 | 0.242 |
| vs hahn | 0.188 | 0.213 |

On the archipelago:
- New greedy defends with fleets: in the head-to-head it builds 1,618, and old greedy loses 1,411 armies at sea against 327 of its own.
- Its projection is 7.6 coasts a turn against 1.8.
- No one takes an island: greedy-only games and games against wolf, hahn or `naval=false` all stall. Variants tried, all of which still stalled:
  - transports carrying 4;
  - fixed card values;
  - the random deal, which puts land wars inside islands;
  - `naval_weight` 2 and 4.

**Conclusions.**
- Sea battles now happen between competent agents (127 in 80 games, from 0).
- Coasts are defended against what can actually land, and transports threaten more coasts.
- On twin-seas-naval the new terms edge the old naval play head-to-head (0.533 ± .029, about 1.1 SE above parity) and win more decisive games against wolf (24 vs 11). Against non-naval opponents they're within noise.
- The archipelago measures defence, not conquest. A one-turn greedy planner never musters a force that can take a defended island: a ship's value is the landing it enables next turn, capacity-2 transports, defenders growing every turn, and enemy fleets now sinking the transports. So **sea power still doesn't decide games with these agents**.

**Next:**
- ~~Multi-turn invasion operations~~: done, see "Invasion plans" below.
- Refit the learned evaluation on naval games, so the sea features get weights, and try MCTS (with naval move filtering) on the archipelago.
- Count reversals per operation.

### Invasion plans (2026-11-26)

Greedy judged every action by the board at the end of the current turn. Staging, loading, escorting and sailing never paid on their own, so on the archipelago nobody took islands. `crates/ai/src/greedy_invasion.rs` adds a plan that greedy keeps between turns, behind `invasions` (default on; `greedy:invasions=false` is the previous play, with the same code paths).

**The plan** (`GreedyAgent::invasion`, kept by `act` like the commitments; `choose` reads it, so `choose`, `act` and `score_actions` agree):
- A target region and a staging sea next to one of our coasts (the port), from which the target's coasts are within one turn's sailing. Landing coasts are enemy coasts in the region that we can't reach by land, and the cheapest one is re-chosen every turn.
- **Force:** a landing is a chain of transport-sized assaults. Each transport's armies fight to the end, and once the coast falls the rest reinforce it. `chain(cap, k, d)` gives the exact P(win) and the expected beachhead (checked against simulation). The force is the fewest transports `k` such that:
  - the chain wins with P ≥ `inv_launch_p` (0.8);
  - the beachhead keeps at least `inv_hold` (1) × (the largest enemy stack next to it + its owner's next reinforcements, which come before ours);
  - both of these hold against what the defender can do once it sees the loaded force: the second-cheapest coast plus `defender_growth`, or the cheapest coast plus its owner's full income.
- **Escort:** the fewest fleets that the strongest single enemy's fleets in reach (entering one at a time) clear with P ≤ 0.3, at most 4.
- **Selection:** value (region bonus + territories / 3) over (cost + defenders + 1). Cost is the armies still to gather (half of the port's connected spare counts as available) plus the transports and escort still to buy. A plan is only started if its cost is at most `inv_max_turns` (5) turns of income. Aborted (region, sea) pairs are tabu for 6 own turns.
- **Each turn the plan plays its next step:**
  - *Reinforce:* armies on the port until the staging coasts hold the force, then the escort, then the transports last, so empty transports wait at sea as little as possible.
  - *Fortify:* the largest spare stack in the port's component moves to the port, keeping each source's threat as a reserve.
  - *Attack:* load once the force meets the standard. The turn after, sail and land in the same turn, all transports on one coast, so the defender gets no warning turn. At launch the beachhead needs only half the planned hold, because turning back wastes the force.
  - With a home emergency (a territory facing ≥ 1.5 × its armies + 3), reinforce and fortify go to normal play that turn.
- **While it waits,** normal play doesn't touch the plan's ships. With `inv_exclusive` (default), normal play never loads or builds transports at all: plans are the only invasions.
- **Ending:**
  - after the landing turn (whatever the result);
  - after `inv_turns` (20) own turns, or `inv_stuck` (8) own turns without progress (readiness: armies, transports and escort against the force);
  - when the cost grows past twice the start, the escort is sunk and the sea closed, or no landing remains.

  **While the force is aboard, the plan never just ends:** it retreats (unloads on the port) and ends once empty, and a landing under way always finishes.

**Leaks found and fixed on the way** (each measured on the archipelago against `invasions=false`; the first version lost 6,000–8,000 armies at sea per 40 games):
- The plan counted as done when the first transport took the coast, so the rest of the landing went elsewhere.
- Right after a coast fell, the cost check fired and recalled the remaining transports.
- The escort was sized against all enemies' fleets combined: an endless arms race.
- Transports were built first and sat empty in the staging sea, to be hunted.
- Aborts while loaded handed the transports to normal play, which kept them at sea to threaten coasts (the sea-terms projection) and lost them in the Inner Sea.
- With plans on, the one-turn transport play kept loading the leftovers of ended plans: 16,433 transport-turns loaded outside any plan in 20 games. That led to `inv_exclusive`.
- The force was sized more loosely than the loading rule, so transports were built and never loaded.

**Results, archipelago** (`maps/archipelago-8x5-1.json`, `deal_regions`, 80 deals = 160 games per pairing, ±se shown). TL = turn limit; islands = regions held at the end that the agent didn't start with; beachheads = coasts taken by landings; eliminated = the agent's seats knocked out.

| matchup | invasions (new) | `invasions=false` (old) |
|---|---|---|
| new vs old | **0.394 ± .023**; draw 0.496; 160/160 TL; territories 10.21 vs 9.79; islands 95 vs 19; beachheads 514 vs 371 | 0.606 |
| vs wolf | **0.814 ± .012**; draw 0.541; 160/160 TL; territories 16.0 vs 4.0; islands 403; 39 wolf seats eliminated | 0.287 ± .018; draw 0.500; territories 10.2 vs 9.8; islands 15 |
| vs hahn | **0.428 ± .024**; draw 0.494; territories 10.7 vs 9.3; islands 170 (6 greedy seats eliminated) | 0.192 ± .012; territories 10.0; islands 2 |
| self-play | 80/80 TL; islands 80; beachheads 406; armies lost at sea 255 | 80/80 TL; islands 4; beachheads 397; armies lost at sea 2,500 |

Placement scores (turn-limit games rank by territories, then armies) understate the invasions: in the many games where nothing changes hands, ties are broken by armies, and the invader has spent some on ships. Draw scores are level, while territories and islands favour the plans.

**Results, twin-seas-naval** (160 games per pairing):

| matchup | invasions | `invasions=false` |
|---|---|---|
| new vs old | 0.500 ± .020; draw 0.516; decisive 0.552 (58 games); 131/160 TL | 0.500 |
| vs wolf | 0.452 ± .021; decisive 0.630 (54); 133/160 TL | 0.495 ± .022; decisive 0.559 (118); 101/160 TL |
| vs hahn | 0.519 ± .020; decisive 0.623 (76); 122/160 TL | 0.506 ± .020; decisive 0.576 (48); 136/160 TL |
| self-play | 63/80 TL | 73/80 TL |

`inv_exclusive=false` (one-turn transport play while no plan is in force):
- Archipelago: 0.376 against old, 0.811 against wolf.
- Twin-seas: 0.469 against old, 0.465 against wolf (113/160 TL).

**Conclusions.**
- **The archipelago stalemate is broken in the sense that islands now change hands:** 80 islands taken in 80 self-play games, against 4. Greedy with plans dominates the baselines that can't use ships: against wolf, 16 territories a seat to 4, and wolf seats eliminated in 39 games.
- **Games still don't end:** every archipelago game hits the turn limit. All conquests happen in the first ~25 rounds. After that, every player's stacks grow by its income each turn (thousands of armies by the end), faster than any muster can catch up. Later landings (59 after turn 200 with a larger budget) don't turn into islands.
- **Twin-seas-naval:** plans tie the old play head-to-head, and games are more often decisive (63 vs 73 of 80 self-play games hit the turn limit). Against wolf the old one-turn play was better (0.495 vs 0.452, about 1.5 se; 8,014 beachheads vs 479). Short straits suit quick single landings, and plans retreat often there: 11,030 armies unloaded at home against wolf.

**Next:**
- ~~Plans with several steps: follow a beachhead up with reinforcement waves from the port~~ (done: `inv_waves`, below; neutral on score).
- Late-game economics on archipelagos: a decisive game probably needs rules (a stack cap, upkeep, or larger transports) as much as a smarter attacker.
- Cut retreat churn on twin-seas: load only when the landing coast can't be reinforced by land.

### Follow-up waves (2026-11-27)

`greedy:inv_waves` (default **off**; `inv_safety`, default 1.0). After the landing turn the plan goes on instead of ending:
- **Reinforce:** all placements on our weakest territory on the island (the lowest safety).
- **Attack:** loaded transports sail to the ferry sea and unload; the next wave loads from the port's coasts (each coast keeps its own threat as a reserve); empty transports go back to the staging sea. When enemy fleets sit in the ferry sea, the escort enters it one fleet at a time if it clears the sea with P ≥ 0.6. Otherwise nothing sails, and anything aboard is unloaded on the port.
- **Fortify:** spare stacks move to the port, as before the landing.
- **Safety** of a territory: armies / (land threat + amphibious threat from `sea.rs` + the largest next reinforcement of a neighbouring enemy + 1).
- **Ending:** every territory of ours on the island reaches `inv_safety`, or the beachhead is lost, or `inv_turns` own turns pass (anything aboard is delivered first). After that, normal play takes the rest of the island over land.
- A home emergency hands reinforce and fortify back to normal play, as before.

**Why the WIP phase almost never ran:** the first version also ended when no coast of ours on the island could be reached through a sea free of enemy fleets. After a landing, the defender's own fleets almost always move into the landing sea. Traces (4 self-play games): of 15 plans that ended after a landing, 8 ended for that reason, 6 because the beachhead had fallen before our next turn, and 1 because it was safe. Placing on the beachhead needs no ship, so a blocked sea now only stops the ferrying. With that fix, 11 of 17 plans end safe and 5 end because the beachhead fell. Waves can't help those 5, since the beachhead falls on the defender's turn right after the landing.

**Results** (80 deals = 160 games per pairing, same seeds for waves on and off; held = regions owned at the end that the seat didn't start with, taken = regions it came to own whole at some point; `tools/island_stats.py`).

Archipelago (`deal_regions`). Every game hits the turn limit, so there are no decisive games:

| matchup | waves on | waves off |
|---|---|---|
| vs `invasions=false` | 0.418 ± .023; draw 0.493; held 138 (taken 149) vs 16 | 0.430 ± .024; draw 0.495; held 124 (140) vs 19 |
| vs wolf | 0.797 ± .014; draw 0.545; held 425 (491); 44 wolf seats out | 0.796 ± .014; draw 0.527; held 404 (464); 29 wolf seats out |
| vs hahn | 0.505 ± .025; draw 0.490; held 198 (229) | 0.459 ± .025; draw 0.495; held 167 (188) |
| on vs off | 0.499 ± .021; draw 0.496; held 78 vs 68; taken 98 vs 95 | 0.501 |

`inv_safety` sweep, waves on vs off on the archipelago: 0.6 → 0.505 (held 69 vs 64), 1.0 → 0.499 (78 vs 68), 1.5 → 0.504 (82 vs 67), 2.5 → 0.509 (84 vs 68). All are within noise on score, and islands held rise a little with the threshold.

Twin-seas-naval:

| matchup | waves on | waves off |
|---|---|---|
| vs `invasions=false` | 0.505 ± .020; draw 0.519; decisive 0.566 (66); 127/160 TL | 0.506 ± .020; draw 0.516; decisive 0.559 (62); 129/160 TL |
| vs wolf | 0.458 ± .021; draw 0.501; decisive 0.611 (60); 130/160 TL | 0.463 ± .021; draw 0.502; decisive 0.599 (54); 133/160 TL |
| vs hahn | 0.516 ± .020; draw 0.552; decisive 0.646 (82); 119/160 TL | 0.509 ± .020; draw 0.546; decisive 0.643 (84); 118/160 TL |
| on vs off | 0.501 ± .021; draw 0.501; decisive 0.521 (48); 136/160 TL | 0.499 |

(Decisive scores count seat-games, so (66) is 33 decisive games.)

**Conclusion:** waves hold about 10–20% more islands (archipelago: 138 vs 124 against old, 425 vs 404 against wolf, 198 vs 167 against hahn) and may help against hahn (+0.046, under 2 se). Elsewhere they are neutral on score, and they don't touch the stalemate: still 160/160 turn-limit games on the archipelago. That is why the flag stays off by default.

**The archipelago stalemate is economic.** With waves on against old, landings won by 25-round bucket (40 games) are 165, 70, 20, 2, then nothing after round 100. At the end the four players hold about 6,800 armies between them. Rule experiments, waves on vs `invasions=false`, 160 games each. Upkeep was a throwaway environment-variable hack, since reverted: income − ⌊own armies / d⌋, at least 1.

| rules | score | draw | TL | decisive games | held (waves / old) | territories | old seats out |
|---|---|---|---|---|---|---|---|
| default | 0.418 | 0.493 | 160 | 0 | 138 / 16 | 10.6 / 9.4 | 0 |
| fixed cards | 0.418 | 0.489 | 160 | 0 | 134 / 20 | 10.5 / 9.5 | 0 |
| transports carry 6 | 0.612 | 0.495 | 160 | 0 | 299 / 15 | 13.5 / 6.5 | 14 |
| transports carry 10 | 0.651 | 0.519 | 160 | 0 | 302 / 21 | 14.1 / 5.9 | 29 |
| fixed + carry 6 | 0.612 | 0.482 | 160 | 0 | 357 / 12 | 13.9 / 6.1 | 24 |
| upkeep d=20 | 0.469 | 0.502 | 160 | 0 | 150 / 8 | 11.2 / 8.8 | 4 |
| upkeep 20 + carry 6 | 0.660 | 0.523 | 157 | 3 | 400 / 22 | 13.9 / 6.1 | 36 |
| upkeep 20 + fixed + carry 6 | 0.640 | 0.535 | 148 | 12 | 479 / 17 | 14.7 / 5.3 | 69 |
| upkeep 10 + fixed + carry 6 | 0.637 | 0.552 | 134 | 26 (all won by waves) | 507 / 21 | 15.0 / 5.0 | 95 |

- Bigger transports keep conquest going late (carry 10: landings won per bucket 330, 205, 87, 42, 23, 13, 7, 3) and double the plans' territorial edge, but no game ends.
- Fixed cards alone change nothing: the end-of-game army total only drops from ~6,800 to ~5,700.
- Upkeep is what makes games end, and only together with bigger transports.
- Under these rules, waves on vs off is still a tie: carry 6 gives 0.486 ± .021; upkeep 10 + fixed + carry 6 gives 0.497 ± .020 (5 decisive games).

### Cheaper transports, upkeep, beachhead hold, asymmetric maps (2026-11-27)

**Rule changes** (the user's decisions):
- Transports now cost 1, the same as an army (capacity still 2). This is the new naval default.
- `upkeep` is a rule option, off by default.

No golden or sample log changed. The greedy golden test plays twin-seas, which has no seas. The viewer's naval samples are old logs and still replay. Three engine naval tests built transports out of a pool sized for the old cost; their pools were adjusted.

**Transport cost 1 vs 2** (greedy with plans vs `invasions=false`, 160 games each):

| map | cost 1 | cost 2 |
|---|---|---|
| archipelago | **0.546 ± .024**, draw 0.494; held 204 vs 15; beachheads kept 57% | 0.430, draw 0.495; held 124 vs 19 |
| twin-seas-naval | **0.523 ± .020**, draw 0.540, decisive 0.587 (46 games), 114/160 TL | 0.506, draw 0.516, decisive 0.559 (31 games), 129/160 TL |

**Building with cheap transports.** The plans build twice as many transports: 34,653 vs 15,933 per 160 archipelago games. They also load about once per transport built (1.05 vs 0.93), so the extra transports don't sit idle, and the share of ships lost is similar (78% vs 68%). Most losses are empty transports sunk after the landing. I didn't re-tune the build logic.

**Beachhead hold** (`inv_hold`; new `inv_hold_all`: hold against all adjacent enemy stacks plus the largest next reinforcement among their owners, plus the amphibious threat). Plans vs `invasions=false`, 160 games each; kept = beachheads still ours at our next turn:

| setting | archipelago score | kept | held | twin-seas score | kept |
|---|---|---|---|---|---|
| default (`inv_hold` 1) | 0.546 | 57% | 204 | 0.523 | 59% |
| `inv_hold=1.5` | 0.567 | 67% | 199 | 0.502 | 59% |
| `inv_hold=2` | 0.564 | 67% | 186 | 0.518 | 59% |
| `inv_hold_all` | 0.515 | 55% | 176 | 0.508 | 60% |
| `inv_hold_all`, `inv_hold=1.5` | 0.537 | 70% | 177 | 0.513 | 70% |

- Bigger holds keep more beachheads (up to 70%), but plans land less often (archipelago beachheads: 1,297 → 548), so islands held don't rise.
- Every score is within about 1 se of the default.
- The defaults are unchanged; `inv_hold_all` is off.

**Asymmetric maps** (`tools/mapbuild/naval_maps.py`, deterministic, standard library only):
- `mainland-islands`: a 30-territory mainland in 5 regions, plus four islands of 2–4 territories. 42 territories, 17 seas.
- `world-naval`: "Americas" (14 territories, 3 regions; two lobes and an isthmus) against "Eurasia-Africa" (26 territories, 5 regions), with two mid-ocean islands. 44 territories, 20 seas. There is no land link between the continents.
- `inland-sea`: a ring of land (34 territories, 6 regions) around a 5-zone inner sea with a 2-territory island in it. The land route goes round; the sea is the shortcut.
- `europe-naval`: `europe-napoleonic` with 13 hand-placed seas. The 10 long sea lanes are removed, including Dover, the Channel and Harwich–Holland, so Britain needs ships. Short straits stay (Øresund, Messina, Gibraltar, Bonifacio, the Dardanelles). The shapes file is copied, so the viewer draws real borders.

The generated maps use a 10 px grid with restricted Voronoi territories and flood-filled sea zones; region bonuses are mapgen's formula × 0.75. `viewer/test/naval-maps.test.mjs` checks that the four maps index and draw.

**Results on the new maps** (default setup: random deal; 80 deals = 160 games per pairing, about ±.02). P = plans (waves off), W = plans with `inv_waves`. "Held (taken)" counts whole regions held at the end that the seat didn't start with (regions completed at some point). "Overseas" is the mean count of territories off the seat's home landmass, at the start and at the end. All of these are in `runs/maps-matrix-summary.md`.

| map | rules | vs `invasions=false` | vs wolf | vs hahn | turn limit (P vs old / wolf / hahn) |
|---|---|---|---|---|---|
| mainland-islands | default | P 0.524 (draw 0.513), W 0.529 | P **0.575** (0.546), W 0.575 | P 0.509 (0.524), W 0.511 | 152 / 126 / 143 |
| mainland-islands | upkeep 10 | P 0.511, W 0.520 | P 0.505, W 0.501 | P 0.503, W 0.514 | 157 / 142 / 150 |
| world-naval | default | P 0.516 (0.522), W 0.519 | P 0.534 (0.530), W **0.552** | P 0.466 (0.498), W 0.470 | 150 / 99 / 143 |
| world-naval | upkeep 10 | P **0.553** (0.540), W **0.557** | P 0.484, W 0.507 | P 0.507, W 0.489 | 149 / 136 / 152 |
| inland-sea | default | P 0.500 (0.517), W 0.502 | P 0.439 (0.467), W 0.434 | P **0.561** (0.577), W 0.564 | 96 / 97 / 86 |
| inland-sea | upkeep 10 | P 0.496, W 0.505 | P 0.418, W 0.417 | P 0.519, W 0.524 | 106 / 107 / 102 |
| europe-naval | default | P 0.516 (0.497), W 0.514 | P 0.444 (0.463), W 0.438 | P **0.381** (0.399), W 0.380 | 157 / 133 / 95 |
| europe-naval | upkeep 10 | P 0.481, W 0.487 | P 0.406, W 0.406 | P 0.357, W 0.364 | 158 / 139 / 128 |

Overseas territories at the end (P; start → end, opponent's end): mainland-islands vs wolf 3.00 → 4.68 vs 1.32; world-naval vs wolf 4.36 → 8.19 vs 1.60, and vs old 5.67 vs 3.82; europe-naval vs old 1.37 vs 1.13.

**Findings:**
- **Waves on vs off: no difference on any map** (all pairs within 0.02).
- **Plans pay most where the sea separates real prizes:**
  - world-naval: 0.553 against old with upkeep; against wolf 8.19 overseas territories to 1.60.
  - mainland-islands: 0.575 against wolf.
  - Against `invasions=false` the gains are small: 0.50–0.56.
- **On europe-naval greedy loses to hahn whatever it does.** The plans score 0.381 and `invasions=false` 0.469. Greedy also loses to hahn on the plain `europe-napoleonic` map (0.419 without seas, 0.391 with `naval=false`), so this is greedy's land play on Europe, not the naval play. Even so, plans there do worse against hahn than one-turn landings.
- **Upkeep 10 doesn't make these maps more decisive.** It lowers income, so games get slower and the turn-limit rate rises (e.g. mainland-islands against wolf 126 → 142). On the archipelago it helped only together with bigger transports and fixed cards (above).
- **Turn-limit rates stay high on the large-continent maps:** mainland-islands 126–157/160, Europe up to 158/160. Inland-sea is the most decisive (86–107/160).

**Viewer:** naval logs replay in the viewer (`viewer/README.md`, "Naval games"): sea zones, coast links and sea lanes on the map, per-owner ship badges with cargo, ship moves and landings in the turn trail, and action-log text for every naval action and event. Demo games are in `viewer/samples/naval-*.jsonl`.

**Not done yet:** naval move filtering for MCTS (it sees naval actions unfiltered, through rollouts that now use greedy's naval play), and sea zones for the real-geography maps.

**Viewer demo:** `viewer/samples/naval-archipelago-greedy-s4.jsonl`, four greedy players on the archipelago (7 sea battles, 22 landings). The viewer tests now check each sample against its own map.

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
