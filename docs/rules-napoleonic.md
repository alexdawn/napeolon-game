# Napoleonic ruleset (draft)

A ruleset for the Napoleonic Europe map that turns Risk's continuous grind into two scales of war: frequent small **skirmishes** between garrisons, and rare, decisive **battles** between field armies led by marshals. It borrows the general mechanics of the Shogun board game (as remembered, see below) and adds supply through foraging, which is what made Napoleonic armies spread out to march and concentrate to fight.

Design goals:
- **March divided, fight united.** Forage limits spread armies out; marching to the guns brings them together for battle. The tension between the two is the strategic core.
- **Home front versus distant fronts.** A small number of marshals, slow garrisons, mustering only at cities and a capital with a real cost when lost all force a visible choice of where force goes.
- **Few, meaningful decisions for search.** Moves are per marshal (3 per player), not per unit. Garrisons are nearly static and can be left to heuristics.
- **Every rule is a `RulesConfig` flag**, staged so each one can be measured on its own (see Staging).

## Inspiration: Shogun's generals (from memory)

Recalled from the board game; worth checking against a copy:
- Each player has **3 generals** (daimyo).
- A general's army is a sheet of **3 rows of 6–7 troops**. Only the **back row** may hold elite samurai; the front two rows hold only lesser-trained ashigaru.
- Generals gain **movement through victories**: 1 move to start, 2 after 3 battles won, 3 after 6, capped at 4.
- **Fleeing is risky:** a retreating army takes a round of hits first.
- **Ronin** (mercenaries) have no army limit but last only one turn. They were hired by sealed bids, the simultaneous-decision case noted in plan.md ("Hidden information").
- **Garrisons are capped at 6 units** a province. Skirmishes happened, but garrisons could rarely bring decisive numbers; only generals' armies could.
- **Samurai were hard to reach:** with casualties taken from the front, elites sat behind 12–14 cheap ashigaru and almost never took hits. That made them very strong, and the screen of cheap units a dominant tactic.
- Less certain: **castles** may have given the defender free extra troops (ronin) in a battle, and **naval invasions** may have given the defender a free round of attacks before the landing force could fire.

## Forces

| Force | Where | Moves | Notes |
|---|---|---|---|
| **Garrison** | a territory | 1 (adjacent, own or enemy) | Any units not in an army, **at most 6 per territory** (hard cap, as in Shogun). Defends its territory; may attack an adjacent territory (a skirmish) |
| **Army** | a territory, led by a marshal | the marshal's moves (1–4) | The only way to move large forces far. One army per marshal |
| **Marshal** | with his army | | 3 per player. Command, experience and the army sheet belong to him |

### The army sheet

An army holds up to **3 rows of 6 units** (18), as in Shogun:
- **Rows 1–2 (line):** line infantry, cavalry and artillery.
- **Row 3 (reserve):** the only row that may hold **elite** units (Guard infantry, heavy cavalry, horse artillery). Elites are strong but scarce, and only a marshal can field them.

The limit is a hard cap, and the rows give the casualty order (row 1 first), so army composition is a real decision with a simple, exact battle model.

**The reserve problem.** With a strict front-to-back casualty order, elites behind 12 line units are almost never hit. In Shogun that made samurai behind a screen of ashigaru close to untouchable. Napoleonic battles had the opposite tension: the Guard was the decisive reserve, but committing it exposed it (Waterloo). So:
- **Row 3 is held in reserve** and neither fires nor takes hits until its owner **commits** it, a decision made after any round.
- Once committed, the reserve fires at elite values and takes hits **alongside** the line: each round, hits are split between the line and the reserve in proportion to the units in each (rounding in the defender's favour), or the attacker assigns every 6 rolled to the reserve.
- An uncommitted reserve still counts for retreat and pursuit, so holding it back is a real option: it keeps the elites safe but leaves the line to fight alone.

That turns "when to commit the Guard" into a decision for the AI, rather than a free screen of cheap units.

### Unit types

A&A-style combat: each unit rolls one die per round and hits on its value or lower (attack / defence).

| Unit | Cost | Attack | Defence | Special |
|---|---|---|---|---|
| Militia (garrison only) | 2 | 1 | 2 | Can't join armies; cheap home defence |
| Line infantry | 3 | 1 | 2 | Attacks at 2 when paired 1:1 with artillery |
| Cavalry | 4 | 3 | 2 | Pursuit hits (see Battles); moves 2 as a garrison when blitzing through empty territory |
| Artillery | 4 | 2 | 2 | Supports one infantry; fires first in round 1 (the grand battery) |
| Elite (Guard) | 6 | 4 | 4 | Army row 3 only; fights and takes hits only once the reserve is committed |

Values are a first guess to be tuned by tournament. The ratio (cavalry for exploitation, infantry plus artillery for assault, elites as the decisive reserve) matters more than the numbers.

## Turn structure

1. **Income and muster:** collect income (territory values, region bonuses, any card rules), pay upkeep, then buy units. New units appear **only in owned cities**, up to each city's production value, or join an army standing in that city. Unspent income may be **saved in the treasury**.
2. **Mercenaries:** optional, see below.
3. **Movement and combat:** armies and garrisons move one at a time. Entering an enemy territory starts a battle at once (as naval combat does in the naval ruleset).
4. **Forage:** apply attrition to every territory over its forage limit.
5. **End of turn:** experience updates and capital checks.

## Supply: forage limits

Supply is a **count per territory**, not a supply-line search:
- **Forage limit** = territory income + 2. A marshal adds his **train** (+4) to the territory he's in. Owned cities and depots add +4 in the territory and +2 next to it.
- **Attrition:** at the end of the owner's turn, a territory over its limit loses ⌈excess / 4⌉ units, cheapest first. It's a soft limit, never an illegal move: a deliberate concentration for one turn of battle is allowed and costs a little.
- **Winter** (optional, every 4th round): limits are halved, so campaigning seasons end.
- **Sieges:** see Fortresses.

**Implemented (step 1, `RulesConfig.forage`, off by default):**
- **Limit:** a territory's map `forage` value if it has one, otherwise `base + floor(bonus_scale × region bonus / region size)` with `base` 3 and `bonus_scale` 2 (a territory in a rich region, big bonus for its size, feeds more). On the generic maps the region term is almost always 1, so the limit is 4 nearly everywhere. The Napoleonic Europe map has hand-set values (below).
- **Attrition:** `ceil(excess / divisor)` (`divisor` 4), never below 1 army, logged as an `attrition` event.
- **Timing** (`attrition_timing`), default `start_of_turn`:
  - `start_of_turn`: paid at the start of the owner's turn, before income. Stacks held through the opponents' turns pay; placing and attacking in the same turn is free, so a player can concentrate to fight but not sit on a concentration. Each player is charged at the same point of their own turn, so no seat is favoured.
  - `end_of_turn`: paid after attacking and fortifying. Also seat-neutral, but leftover placements pay at once, before they could ever defend.
  - `end_of_round`: a supply phase after the last seat, for everyone at once. Thematic, but seat-unfair with our fixed turn order: the last seat's fresh placements pay immediately, while the first seat's had a whole round to be used or moved. It stays as a low-priority option. It only becomes reasonable if turn order varies per round (for example, a future bid for turn order, as in Shogun), because then no seat is always last. (In the short check the seat differences stayed within noise; see `docs/notes.md`.)
- **Decision (2026-11-24):** `start_of_turn` is the rule: attrition at the start of the owner's next turn, before reinforcements.
- **Winter:** `winter_every` rounds (0 = off) multiply limits by `winter_factor` (0.5), map values included.
- Marshal trains, cities and depots wait for steps 2 and 5. Results: `docs/notes.md`, "Napoleonic step 1: forage" and its follow-up.

**Napoleonic Europe forage values.** Set by hand from three things, judged for c. 1800: climate and growing season, population density (an army foraged off peasants' stores, so people meant food), and arable land against mountain, forest, marsh and steppe. Sources are general historical geography rather than data: the well-known contrasts of the period (Flanders, Lombardy and the Paris basin as Europe's granaries and densest countryside; the Spanish meseta where "large armies starve, small ones are beaten"; the Polish and Lithuanian mud and forest of 1806-07 and 1812; Alpine, Balkan and Scandinavian uplands), checked against modern arable-land and 1800 population-density maps from memory. Treat them as a plausible first pass, not as measured data.

The scale matches the default formula so the rules stay comparable: on this map the formula gives 3–4 (mean 3.8, total 233); the hand values run 2–7 (mean 4.1, total 253). 7 is the richest farmland of the period, 2 is land where large armies starve. They live in `tools/mapbuild/configs.py` (`EU_FORAGE`, with a reason each), and the builder writes them into the map.

| territory | forage | reason |
|---|---|---|
| Ireland | 5 | densely peopled (about 5 million), potatoes and grain; wet |
| Northern England | 5 | dense, industrialising towns; upland pasture in the Pennines |
| Scotland | 3 | Lowlands farmed, Highlands thinly peopled on poor soils |
| Southern England | 7 | the richest farmland and densest countryside of the isles, London market |
| Wales | 3 | upland pasture, thin population |
| Andalusia | 4 | fertile Guadalquivir valley, but dry hot summers |
| Aragon and Catalonia | 4 | Catalonia rich and populous, Aragon arid |
| León and Galicia | 3 | poor uplands; Galicia crowded but subsistence farming |
| Morocco | 3 | semi-arid, little surplus within reach of an army |
| New Castile | 2 | the meseta: dry, empty and poor, where large armies starve |
| Portugal | 4 | coastal farming and the Lisbon region; poor interior |
| Aquitaine | 5 | Garonne valley grain and wine |
| Brittany and Normandy | 6 | Normandy's rich pasture and grain (Brittany poorer) |
| Burgundy and Lyonnais | 6 | Saône valley grain and wine, dense |
| Champagne and Lorraine | 6 | open grain plains, the invasion route into France |
| Languedoc | 4 | dry Mediterranean, vines more than grain |
| Provence and Corsica | 3 | dry and mountainous |
| Île-de-France and Picardy | 7 | the Paris basin, France's richest grain land |
| Baden and the Palatinate | 6 | upper Rhine valley, dense and fertile |
| Bavaria | 5 | Danube farmland |
| Brabant and Flanders | 7 | the most densely peopled and intensively farmed land in Europe |
| Holland | 6 | very dense and rich, if food-importing |
| Switzerland | 3 | the Alps: little grain, narrow valleys |
| Westphalia and Hanover | 5 | mixed farming; heath and moor in the north |
| Brandenburg | 4 | sandy soils, the 'sandbox of the Holy Roman Empire' |
| East Prussia | 4 | grain exporter, but sparsely peopled |
| Pomerania and Posen | 4 | grain plains, thin settlement |
| Saxony | 6 | dense, fertile and industrious |
| Silesia | 5 | dense, fertile Oder valley |
| Warsaw | 3 | poor peasantry, bad roads, mud; the hungry winter campaign of 1806-07 |
| Austria | 5 | Danube valley and Vienna |
| Bohemia | 6 | fertile and dense |
| Hungary | 5 | the great plain's grain, but sparse |
| Illyria | 3 | karst uplands |
| Transylvania | 3 | uplands and forest |
| Lombardy-Venetia | 7 | the irrigated Po valley, Italy's richest land |
| Naples | 5 | fertile Campania, poor interior |
| Papal States | 4 | Apennines, with fertile Romagna |
| Piedmont | 5 | upper Po valley, Alpine fringe |
| Sardinia | 2 | poor and malarial |
| Sicily | 4 | grain island, large estates |
| Tuscany | 5 | intensively farmed hills |
| Denmark | 5 | grain and cattle |
| Finland | 2 | forest and lakes, thinly peopled, short summers |
| Norway | 2 | mountains and fjords, imported grain |
| Sweden | 3 | thin settlement outside the south |
| Crimea and the Steppe | 3 | steppe, newly settled |
| Ingria | 3 | St Petersburg on forest and marsh, poor soils |
| Kyiv and Volhynia | 4 | black earth, but sparsely peopled |
| Lithuania | 3 | forest and poor roads; the starving advance of 1812 |
| Livonia | 3 | forest and marsh, grain exported through Riga |
| Muscovy | 4 | the populous core, on poor soils with long winters |
| White Russia | 3 | forest and marsh |
| Albania and Epirus | 2 | mountains, subsistence farming |
| Anatolia | 3 | dry plateau, coastal plains far apart |
| Greece | 3 | rocky, little grain |
| Macedonia | 3 | uplands and coastal plains |
| Moldavia | 4 | grain lands |
| Rumelia | 4 | Thracian plains, Istanbul |
| Serbia | 3 | forested uplands |
| Wallachia | 4 | Danube plain grain |

Garrisons are capped at 6 anyway, so forage mainly bites armies and stacks of armies. The effect: a big army must keep moving into fresh territory or sit near its depots, and two marshals can't share a territory for long. Deep offensives slow as they outrun their bases, as in Russia 1812.

## Marching to the guns

When a battle starts, **friendly armies in adjacent territories may join it**, attacker's side and defender's side alike. They join in seat order, and joining doesn't use their movement. Garrisons can't join.

This is what makes dispersal workable: corps one territory apart are each fed, yet fight together. It rewards keeping marshals within supporting distance, and punishes an enemy army that wanders out of support.

## Battles

- **Skirmish:** garrison against garrison, or anything without a marshal on either side. Fought to the end with no retreat, as in Risk. Small, frequent, and cheap to resolve.
- **Battle:** at least one army on each side. Fought in rounds:
  1. Artillery fires first in round 1.
  2. Both sides roll. Hits are taken in row order (row 1 first, elites last).
  3. After each round, the attacker and then the defender may **retreat** to an adjacent territory they own. A retreating army **first takes a free round of hits** (as in Shogun), and the winner's **cavalry adds a pursuit hit each**. Pursuit is where armies were destroyed, and it's cavalry's distinctive role.
- **Amphibious landings:** the defender fires one **free round** before the landing force can fire (Shogun's naval invasion rule, as remembered). With the naval ruleset's landing as an all-in assault with no retreat, this makes landing on a defended coast costly, and makes an undefended or weakly held coast the real prize. It should also become a flag in the naval rules (proposed name `landing_first_round`; not implemented yet).
- **The loser's marshal:** if his army is wiped out, the marshal is captured or killed on a roll (say 4+). A replacement costs a lot and starts back at 1 move with no experience.

Exact odds remain possible. The state is the units left in each row, and the casualty order is fixed. Retreat follows a policy (retreat when P(win) drops below a threshold), which turns the battle into a DP with a stopping rule. The threshold is a personality knob, like `attack_threshold`.

## Experience

As in Shogun, marshals earn movement by winning battles (skirmishes don't count):

| battles won | moves |
|---|---|
| 0–2 | 1 |
| 3–5 | 2 |
| 6–8 | 3 |
| 9+ | 4 (cap) |

A veteran marshal is an asset worth protecting, and a reason to risk a battle.

**Two skills.** A marshal has two skills that grow with victories: **movement** (1 to 4, as in the table) and **supply** (his forage train, the extra armies his territory feeds, say +4 rising by +2 a level to +10). Each battle won earns a level, and the player **chooses which skill** it goes to (the table above then counts levels in movement, not battles). This gives two kinds of veteran:
- **Fast raiders** (movement): reach, strike deep, march to the guns from further away, but must keep moving or starve.
- **Heavy armies** (supply): slow, but can sit on a front, hold a big concentration, or besiege a fortress without bleeding.

It's a real decision for the AI, with long-term consequences: which theatre the marshal serves, what the opponents' marshals are, and whether the war ahead is one of manoeuvre or of sieges. It suits the plan's operation and theatre ideas (a heavy marshal anchors a theatre; a fast one is the reserve the coordinator sends where it's needed).

## Marshals: implemented (step 2)

`RulesConfig.marshals` (off by default; omitted from serialised configs when default). Choices made for the first version:

- **Armies are an overlay on territory totals.** `armies[t]` still counts every unit on a territory (so battles, stats, features and replays keep working); each marshal leads `units` of them, and the rest are the territory's garrison.
- **Start:** each player's 3 marshals stand on their 3 largest territories, leading all units there but one (up to 18). Movement 1, supply 0.
- **Caps:** an army holds at most 18 units (rows and elites wait for step 4). A garrison may not be *raised* above 6 (placement, occupation, fortify); a garrison that starts above 6 isn't cut.
- **Mustering:** a placement fills the territory's garrison up to 6, then its armies up to 18. What doesn't fit spills to the nearest own territories with room (breadth first over the map), and what fits nowhere is lost (`reinforcements_lost`). Card territory bonuses go only into the card's territory, as far as it has room. Spilling keeps agents that place whole pools legal.
- **Garrisons** attack (`attack`/`blitz`) and fortify only with garrison units, keeping one back unless an army with units holds the territory. They move one step a turn: a territory a garrison took this turn can't attack or fortify again that turn, fortify is to an adjacent territory only, and occupying moves at most 6 (asking for more is clamped, so agents unaware of the caps stay legal).
- **Armies** (`march_army`) march to an adjacent territory, up to their movement skill a turn. Into an own territory it is a move; into an enemy one an attack with every unit, fought to the end (retreat comes in step 3), which ends the army's turn. If the army is the only thing holding its territory, one unit stays behind. A win moves all survivors in.
- **Experience:** a battle won by an army, attacking or defending (a defending army wins when the attack fails), gives its marshal one level to spend (`level_up`, any time in the owner's turn): movement 1 to 4, or supply 0 to 3 (train 4 + 2 per level, so +4 to +10). Levels beyond both maxima are not banked.
- **Forage:** each marshal's train adds to the forage limit of the territory it stands on.
- **Lost marshals (minimal version):** a marshal is lost when its attacking army is destroyed or its territory is taken. It returns after 3 of its owner's turns, with an empty army, on the owner's largest territory, keeping its skills. A player who is eliminated loses its marshals for good.
- **Logs:** new actions `march_army`, `level_up`; events `army_moved` (changes totals), `army_battle` (after the `battle` an army took part in), `marshal_victory`, `marshal_level`, `marshal_lost`, `marshal_placed`, `reinforcements_lost`; the setup and `turn_end` lines carry a `marshals` snapshot (see `docs/log-format.md`).
- **Agents:**
  - greedy marches armies towards the best target they can take at its attack threshold, attacks with them, and levels supply when its army's territory is over the forage limit, movement when the nearest target is out of reach. Under forage it musters only what a territory (with trains) can feed, and a starving army with nothing in reach marches to fresh territory (the train moves with it).
  - hahn, wolf and aggressive use armies through `crates/ai/src/marshal_util.rs`, our extension (their sources predate marshals): an army attacks by the agent's own rule (hahn's High Chance: more attackers than defenders, any target for Full Force and Random; aggressive's outnumbering rule, best odds first; wolf: P(win) at least 0.5, preferring its target continent), otherwise marches one step towards the nearest such target or out of starvation; levels by the same simple rule; placements clamped to the muster and forage room.
  - MCTS keeps only the marches greedy finds useful and greedy's level choice in its coarse action set; its rollouts and priors are greedy's.
  - passive and random don't use marshals deliberately, but play legal games.

## Battles: implemented (step 3)

`RulesConfig.battles` (off by default, needs marshals; omitted from serialised configs when default). Choices made for the first version:

- **Army battles in rounds.** An army's attack (`march_army` into an enemy territory) is fought in rounds of `rolls_per_round` (3) dice rolls. After each round the attacker decides: `continue_battle` or `retreat_battle` (a `battle` phase between them). Garrison attacks (`attack`, `blitz`) stay skirmishes fought to the end.
- **Marching to the guns, by choice** (2026-11-26; before, every adjacent army joined automatically). An army can join a battle if it could march to the battle territory: a path through its owner's territories with the last step into the battle territory, no longer than its marches. For the attacker that is the marches it has left this turn (an army that already marched or fought can't join; joining uses up its marches); for the defender, its movement skill.
  - **Attacker:** declaring an army attack (`march_army` into an enemy territory) opens a `join` phase whenever another of the attacker's armies is within reach. The attacker commits armies one at a time (`join_battle { marshal }`) and starts the battle with `continue_battle`. One small action per army keeps MCTS's branching low and is easy for a UI to drive (click armies, then fight).
  - **Defender:** a standing rule, not a decision: its armies within reach join, largest first, while its chance of holding is below `defender_join_p` (0.6). The defender doesn't act during the attacker's turn anywhere in the engine (agents, MCTS rollouts, logs and the human UI all assume the current player decides), so like the defender's retreat this is a rule; a simultaneous-decision step (as planned for mercenary bids) could make it a choice later.
  - Everything the armies of one territory commit together leaves at least one unit at home. Joined armies fight from where they stand and take their losses there (`army_losses`). Defender losses fall on the joined armies first (the field army covering the territory) and on the target itself only once they are gone.
- **Retreat costs a free round and pursuit.** A retreating side first takes up to 3 dice from the winner, each hitting on 4+, plus pursuit dice for a quarter of the winner's army units (rounded up), each hitting on 5+. Cavalry doesn't exist until step 4, so the pursuit share stands in for it; with unit types, pursuit should come from the cavalry.
- **The defender's retreat is a standing rule**, so play stays in strict turn order: its armies withdraw when their chance of holding (battle odds, fighting on to the end) drops below `defender_retreat_p` (0.2). Armies on the target withdraw to the defender's adjacent territory with the most units (with no such territory they fight on); joined armies just stop fighting. A garrison on the target fights on alone.
- **The attacker's retreat is the agent's decision.** Attackers retreat to where they came from (they never left). greedy retreats when P(win) drops below `retreat_p` (0.3, a personality knob); hahn with High Chance once it no longer outnumbers the defenders (Full Force and Random fight on); aggressive only when outnumbered two to one; wolf below P(win) 0.35. The odds are the existing battle-odds table for fighting on to the end. `crates/ai/src/retreat_odds.rs` adds odds under a retreat threshold (a round-by-round DP that charges the free round and pursuit of a retreat) with the joining armies counted; greedy uses them with `retreat_odds=true`, off by default because they didn't help (see `docs/notes.md`). Joining stays automatic: agents don't choose which armies join.
- **A marshal whose army is destroyed** is killed on a d6 roll of 1–2 (returns after twice the step-2 wait) or captured on 3–6 (the step-2 return rule). `marshal_lost` then carries `fate`.
- **Experience:** a won army battle gives the attacking lead marshal a level; a battle the attacker loses or retreats from gives the defending marshal one.
- **Logs:** actions `continue_battle`, `retreat_battle`; events `army_losses` (a joined army's losses at its own territory), `pursuit` (losses of a retreating side, with how many came from pursuit dice), `retreat`; each round's `battle` event carries the losses on the attacker's origin and the target. See `docs/log-format.md`.

## Unit types: implemented (step 4, 2026-11-27)

`RulesConfig.units` (off by default, needs marshals and battles; omitted from serialised configs when default): `enabled`, `cavalry_cost` (2), `artillery_cost` (3; 2 until the balance pass), `cavalry_row` (6), `artillery_row` (6), `pursuit_dice` (2; 1 until the balance pass) and `pursuit_value` (3), `cavalry_screen` (0). The last three are the balance levers (below, "Balance (2026-11-27)"). It implements the design below, with the user's decisions (2026-11-27) and these choices:

- **State:** territory totals stay the truth (`armies[t]`); `GameState.cavalry[t]` / `artillery[t]` and each marshal's `cavalry` / `artillery` say how many of those units are of each type (the rest are infantry). A garrison's composition is the territory's minus its armies'.
- **Raising:** `raise { territory, unit, count }` costs `count * cost` points; `place` stays infantry. Infantry fills the garrison first, then armies (as before); **cavalry and artillery fill the armies' rows first**, then the garrison (they are bought for the armies; with garrison-first, a raise next to a garrison with room would never reach the army). Rows: at most 6 cavalry and 6 artillery per army, 18 units in all; overflow spills like any placement.
- **Typed moves (decided):** `occupy_units { units }` and `fortify_units { from, to, units }` take any mix `[infantry, cavalry, artillery]` within the usual limits (free garrison units, one unit left behind, garrison cap). Plain `occupy` / `fortify` with a count move the default mix (infantry first, guns kept back). The unit left behind (garrison attacks, army marches) is the cheapest: an infantry if there is one, then an artillery. `legal_actions` lists the default plus a few candidate mixes (`units::candidate_mixes`: infantry first, cavalry forward, guns first) of the maximum count, so search stays small; `apply` accepts any legal mix, so a UI can offer per-type counters.
- **Combat (one model for battles, blitzes and skirmishes):** Shogun-style phases with A&A dice (`crates/engine/src/units.rs`). An opening salvo by both sides' artillery (army battles and blitzes); each round a ranged phase (artillery, both sides at once) then a melee phase (infantry and cavalry), casualties removed after each phase (infantry, then artillery, then cavalry; across a side, from the largest holder of each type; joined defending armies before the target). Attack: infantry 1 (2 when supported, one per artillery), cavalry 3, artillery 2; defence 2 for all. An army battle round is now one ranged plus one melee phase (the first also has the salvo); `attack` is one round with every free garrison unit, `blitz` the salvo plus rounds to the end. If both sides would be wiped out in the same phase the defender keeps its last unit (no territory is left empty).
- **Retreat:** the retreating side takes a free round (every unit of the winning side fires once at its value) and then **pursuit from cavalry only** (each of the winner's cavalry rolls `pursuit_dice` dice hitting on `pursuit_value`; default two dice at 3, one die until the balance pass). **Cavalry screen** (`cavalry_screen`, off by default): each cavalry of the retreating side rolls one die and cancels one of those hits on `cavalry_screen` or less (free-round hits first, then pursuit). The screen dice are only rolled when it is on. The step-3 stand-in (`free_hit`, `pursuit_share`, `pursuit_hit`) is unused with unit types.
- **Odds:** the engine's standing rules (defender joining and retreat) and agents use `units::estimate`: 256 simulated battles per pair of compositions, on a seed derived from the forces (deterministic, never drawing from the game's dice), cached per thread.
- **Attrition** takes infantry first, across the garrison and the armies there (then artillery, then cavalry).
- **Naval cargo is untyped:** loading takes plain counts (types are dropped cheapest first if a garrison runs out of infantry) and lands infantry. The Napoleonic rules are not meant for naval maps yet.
- **Agents:** greedy (`crates/ai/src/greedy_units.rs`) raises for armies near an enemy: it compares what 6 points buy (6 infantry, or as many cavalry or artillery as they pay for, within the army's room, rows and forage) by the simulated chance of the army winning an attack against an all-infantry defender sized so the infantry option wins about half the time, and raises the typed bundle if it beats infantry by 0.02 (`greedy:raise=false` plays infantry only). Each option also counts its cavalry's value in retreats, which a fight to the end leaves out: with chance `greedy:raise_retreat` (0.3) the enemy retreats and the option's cavalry pursue (cavalry x `pursuit_dice` x `pursuit_value`/6 hits), and with the same chance the army retreats and its cavalry screen (cavalry x `cavalry_screen`/6 hits saved, at most a third of the defenders); hits count at the slope of the infantry option's P(win) per defending unit. Its army attack, march, join and retreat decisions use the typed estimate. **Hahn, wolf and aggressive use the typed estimate too** (`marshal_util::typed_attack_p`, `typed_blitz_p`, `battle_action_typed`, `join_action_typed`; their own armies are all infantry): hahn's High Chance "outnumbers" becomes typed P(win) > 1/2 for attacks, blitzes, joins and retreats; aggressive attacks and blitzes at typed P(win) > 1/2 (ranked by it) and retreats below 0.1 (its "outnumbered two to one"); wolf uses its thresholds (attack 0.5, join below 0.8 for +0.03, retreat 0.35) and its blitz evaluation (P(win), expected survivors) on the typed estimate (`units::estimate_losses`). They still place infantry only. MCTS keeps count-based rules (it ignores raises and typed moves).
- **Logs** (`docs/log-format.md`): `placed.unit`, `battle.by_unit`, `moved.units`, `army_moved.units`, `by_unit` on `army_losses`, `pursuit`, `attrition`; the marshals snapshot carries `cavalry` / `artillery`, `setup` the per-territory arrays, `turn_end` each player's `units`. Old logs read as before. `arena features` replays the types (checked against `turn_end.units`) and adds `cavalry_share`, `artillery_share`, `gun_support`; the viewer's army badge shows `⚔12: 8i 2c 2a`.

Results are in `docs/notes.md` ("Step 4: unit types").

### Balance (2026-11-27)

The user's decisions after step 4: cavalry 2, artillery 3; greedy's raise comparison values pursuit; typed odds for hahn, wolf and aggressive; and two levers for cavalry, tried on a small grid: **(a) stronger pursuit** (`pursuit_dice` 1 or 2, `pursuit_value` 3 or 4) and **(b) a cavalry screen** (`cavalry_screen` 0, 3 or 6). Chosen: **2 pursuit dice at 3, no screen.** It is the only setting tried where greedy that raises beats infantry-only greedy (.552 with escalating cards; .491 with one die), and it fields 25% cavalry, 8% artillery, 67% infantry, with pursuit about 1.5-2.4% of combat losses. The screen added a little cavalry and no score, so it stays available but off. Results in `docs/notes.md` ("Unit types: balance").

### The design as reviewed (2026-11-26)

A pinned-down, Axis & Allies-simple version of "Unit types" and "The army sheet" above, fitted to the engine as it stands (territory totals with army overlays). Where the implementation differs (phased combat, typed moves, bombardment by both sides, raised units filling army rows first), the list above wins.

**Three types, no elites in the first version.**

| Unit | Cost (reinforcement points) | Attack | Defence | Special |
|---|---|---|---|---|
| Infantry | 1 | 1 | 2 | Attacks at 2 when supported by an artillery (one infantry per artillery) |
| Cavalry | 2 | 3 | 2 | Pursuit: each pursues a retreating enemy (below) |
| Artillery | 2 | 2 | 2 | Bombardment before round 1; supports one infantry |

Each unit rolls one d6 per round and hits on its value or less (attack for the attacker, defence for the defender), as in A&A. Costs are in today's reinforcement points (one point = one army now), so income stays as it is and infantry-only play is exactly as strong as now in numbers; values are first guesses to tune by tournament. Elites (Guard, row 3, committed reserve) are left out of the first version: with A&A casualty choice they need the reserve-commit rule to avoid the "screen of cheap units" problem, and that is best measured after the three basic types work. The design keeps room for them (row 3).

**Raising.** `place` keeps meaning infantry (so agents that ignore types stay legal). A new `raise { territory, unit, count }` buys cavalry or artillery at 2 points each, mustered like any placement (garrison first up to 6, then armies up to 18, spill to the nearest room).

**Rows of 6 within the 18 cap.** An army holds at most 6 cavalry and 6 artillery (one row each); infantry fills the rest, up to 18 in all. That makes composition a decision without a row-by-row sheet: a fast, cavalry-heavy army for pursuit and raids, or an infantry-and-guns army for battles and (later) sieges. Units mustered beyond a type's row limit spill like any overflow.

**Garrisons hold types too.** A territory's garrison is a small composition (at most 6 units of any types). Garrison attacks, occupation and fortify move units in a fixed order (infantry, then cavalry, then artillery), so actions keep their current shape; a typed move can come later if agents need it. Attrition removes infantry first.

**Combat with types** (army battles and skirmishes alike, so there is one combat model):
- **Bombardment:** before round 1 of a battle, each side's artillery fires once at its attack value; hits are removed before round 1 (both sides fire at the same time).
- **Rounds:** all units fire at once; casualties are taken cheapest first and keep cavalry longest (infantry, then artillery, then cavalry). An army battle round is one A&A round (it replaces today's 3 dice rolls per round); after each round the attacker continues or retreats as now; skirmishes are fought to the end as now.
- **Retreat and pursuit:** the retreating side takes a free round of the winner's fire (each winner unit rolls once, no return fire), and then each of the winner's cavalry rolls again, hitting on its attack value (3). This replaces today's flat stand-in (3 dice on 4+ plus dice for a quarter of the winner's units on 5+): pursuit now comes only from cavalry.
- **Joining, defender retreat, marshal fate and experience** are unchanged from step 3.

**Agents.** Battle odds with types can't use the Risk table. Agents get simulation-based estimates (a few hundred simulated battles per composition pair, cached), used by greedy's attack, join and retreat decisions and by `marshal_util`. Rough raising rules: greedy raises artillery for armies with infantry and no gun support, and cavalry up to a quarter of an army that attacks often; hahn, wolf and aggressive raise infantry only (`place`), so they stay as they are and show what types are worth.

**Logs, viewer, features.**
- `placed` gets an optional `unit` field.
- `battle` (and the other loss events) gets an optional `by_unit` breakdown, so totals stay the state change and replays keep working.
- The setup and turn_end snapshots carry each army's and each garrison's composition.
- The viewer's army badge shows the composition (`⚔12: 8i 2c 2a`).
- New features: cavalry share and artillery share of a player's units, and the armies' mean gun support.

**Review answers (user, 2026-11-27).** Elites later; typed moves in any mix (agents use a few candidate mixes); artillery fires for both sides; Shogun-style phases (salvo, then ranged and melee phases each round); only cavalry pursues; cavalry cost a parameter, measured at 2 and 3.

## Mercenaries

Like ronin: hired troops with **no army limit** that **last one turn** and then leave (or desert to the highest bidder).
- Hired by **sealed bid** at the start of the round. Every player bids from their treasury at the same time; the highest bid gets the block, and ties go to no one.
- They're placed with any army or in any owned city, and fight that turn only.
- They give a short burst of strength for a decisive battle, and they're the testbed for simultaneous decisions (regret matching / CFR-style bidding, see plan.md).

## Cities, capital and treasury

- **Cities** are the only muster points, each with a production value. Losing one cuts production as well as income.
- **Capital:** if it's captured, the captor **takes the treasury**, the owner **can't muster** until it's retaken, and income is **halved**. This makes a home guard rational, and gives a deep strike real value.
- **Treasury:** saving is allowed, which is a new decision (save for mercenaries or a fleet, or spend now). Saving also makes the treasury a target.

## Fortresses

Shogun's castles seem to have given the defender extra troops, much like free ronin. A Napoleonic fortress does the same, plus a siege rule:
- **Fortress garrison bonus:** a defended fortress territory adds **free defenders** for each battle fought there (say 3 militia, like one-battle mercenaries). They don't count against the garrison cap and vanish after the battle.
- **Defence +1** for garrison units inside (not for a marshal's army sheltering there, which is fighting in the field).
- **Siege:** instead of assaulting, an army may besiege by staying next to the fortress. After 2 of its owner's turns, the free defenders are gone (starved out), and after 4 the garrison surrenders if it's outnumbered. Besieging armies count against the forage limit where they stand, so long sieges cost attrition.
- Fortresses can't be built in the first version (map feature only: Mainz, Antwerp, Danzig, Gibraltar, Kronstadt…).

The effect: a few key points that can be masked and bypassed (like the "fortress belts" of the period), costly to storm, and a reason for marshals to carry artillery.

## Naval hooks

*Implemented in phase 4 (2026-11-29; `docs/europe.md`, "Phase 4"): marshals embark with their armies, ship groups, landings as army battles (the free first round is the option `naval.landing_first_round`, off by default). The blockade is not built.*

Builds on `docs/rules-naval.md`:
- **Transports carry a whole army** (with its marshal) or garrison units. Seaborne armies can't join battles from the sea.
- **Landing penalty:** the defender's free first round (see Battles) applies to every landing.
- **Blockade:** a fleet in a sea next to an enemy port city cuts that city's production and part of its income (the Continental System, in reverse). This gives fleets steady value between invasions.

## AI implications

- **Search space:** with 3 marshals per player, a turn is about 3 army moves (each with ~1–4 steps and a few targets), plus muster and garrison choices that greedy heuristics can make. That's far smaller than per-unit A&A movement, so MCTS can spend its budget where decisions matter.
- **Operations:** a marshal is the natural place for a persistent operation object (target, theatre, commitment), and assigning marshals to theatres is the coordinator auction from plan.md, with a short concrete list of things to bid for.
- **Evaluation features** for the learned evaluation (`ai::features`): enemy armies within reach of my capital and cities, units over forage limits, marshals' experience and command used, armies within mutual support distance, and treasury.
- **Battle oracle:** an army-battle DP over row contents with a retreat threshold, cached like `BattleOdds`.

## Behaviour metrics

- **Concentration:** distance between friendly marshals over time (dispersal while marching, concentration before battle).
- **Attrition lost:** units lost to forage, against units lost in combat.
- **Decisive battles:** battles that end an army; pursuit losses as a share of all losses.
- **Home guard:** force within 2 moves of the capital, against the threats within reach.
- **Mercenary bids:** amounts bid against the battle outcomes they bought.

## Staging

Each step is a flag, measured on its own before the next:
1. ~~**Forage limits and attrition**, with Risk units and combat. Tests supply alone; armies should spread out.~~ Done (2026-11-24): stacks stay small and stalemates mostly end; see `docs/notes.md`.
2. **Marshals:** armies, command limits, garrisons, movement by experience. First version done (2026-11-24, `RulesConfig.marshals`); see "Marshals: implemented (step 2)" below and `docs/notes.md`.
3. **Battles:** marching to the guns, retreat with a free round of hits, pursuit. First version done (2026-11-25, `RulesConfig.battles`); see "Battles: implemented (step 3)" below and `docs/notes.md`.
4. **Unit types and the army sheet** (rows, elites), A&A combat.
5. **Cities, capital, treasury.**
6. **Mercenaries** (sealed bids) and **blockade**.

## Open questions

- Is the committed reserve rule (hits split by proportion) enough to stop cheap screens dominating, or should elites also be limited per marshal (say at most 6, the reserve row)?
- Castles and naval invasions are remembered less clearly than the rest. If the originals worked differently, it doesn't change the fortress and landing rules above, which stand on their own.

- Fixed 3 marshals, or more as the empire grows (with a cap)? Can marshals be bought back after capture?
- Should garrisons be able to attack at all, or only defend and reinforce?
- Should a marshal's experience carry a combat bonus too, or movement only (as in Shogun)?
- Forage limit by income, or a separate per-territory value on the map?
- How do cards fit: keep Risk cards, or replace them with something like objectives?
- Is the land move limit for garrisons (1) enough to make fronts matter, or should garrisons also be limited in how many may attack per turn?
