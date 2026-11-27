# Napoleonic Europe: nations, starts and the `napoleonic-europe` preset (design draft)

Status: **a draft for the user's approval** (2026-11-27). Nothing here is implemented yet, except where marked. Decisions needed are collected at the end ("Decisions for the user").

The aim is a thematic game on `europe-napoleonic` / `europe-naval` (61 territories, 10 regions; the naval version adds 13 seas and cuts Britain off by sea). It should be asymmetric like Axis & Allies: the nations start unequal in land, income, armies and fleets, but every nation should have a real chance. The user's decisions so far:
- Region-based starts.
- Fixed cards (escalating is dropped until mercenaries replace it).
- An invasion of Great Britain must be possible.
- Asymmetric maps, but contestable.

## 1. Nations and starts (around 1805)

### The six nations

The five great powers of 1805, plus **Spain** as the sixth (recommended), with the Ottoman Empire as a strong neutral. The alternative sixth is the Ottomans, with Spain neutral; see the decisions.

Why Spain: it borders France, so France gets a second front (as in 1808–14), and Iberia gives Britain a place to land (Portugal, as in 1808). The Ottomans are peripheral to the Napoleonic story. As a player they would mostly fight Russia and Austria in the Balkans. As a neutral block they are a big, well-garrisoned prize on Russia's flank.

Starting territories use the existing territories. Each nation holds whole regions where history allows. Income on this map is `max(3, territories / 3) + region bonuses`, so **region bonuses decide income**. A nation with a complete region has an income of about 7–9; one without has 3.

| nation | territories (count) | complete regions | income | land armies | other | marshals (start) |
|---|---|---|---|---|---|---|
| **France** | the 7 of France; Brabant and Flanders, Holland (Batavian Republic), Piedmont, Lombardy-Venetia (Kingdom of Italy) (11) | France (+6) | **9** | 38 | | Napoleon (Île-de-France), Davout (Brabant), Masséna (Lombardy) |
| **Britain** | the British Isles (5) | British Isles (+2) | 5 **+3 trade** = 8 | 16 | naval map: 4 fleets, 2 transports (Channel, North Sea) | Wellington (Southern England), Moore (Northern England); 2 marshals |
| **Austria** | Austria, Bohemia, Hungary, Illyria, Transylvania (5) | Habsburg Lands (+4) | 7 | 30 | | Archduke Charles (Austria), Mack (Bohemia), Archduke John (Illyria) |
| **Prussia** | Brandenburg, East Prussia, Pomerania and Posen, Saxony (ally), Silesia, Warsaw (6) | Prussia and Poland (+5) | 8 | 24 | | Brunswick (Brandenburg), Blücher (Pomerania), Hohenlohe (Saxony) |
| **Russia** | the 7 of the Russian Empire (7) | Russian Empire (+5) | 8 | 34 | naval map: 1 fleet (Baltic) | Kutuzov (White Russia), Bagration (Lithuania), Bennigsen (Kyiv) |
| **Spain** | the 6 of Iberia and Morocco, Portugal included (6) | Iberia (+2) | 5 **+1 silver** = 6 | 18 | naval map: 2 fleets (Western Mediterranean, Iberian Atlantic) | Castaños (Andalusia), Blake (León), Palafox (Aragon) |
| neutral | see below (21) | | | about 3 a territory | | |

How the asymmetry comes out:
- **France is strong and central.** It has the best income, the most armies, three good marshals and the richest forage (the Paris basin and Flanders at 7). It borders everyone except Russia. Its natural growth is into the neutral German and Italian states, which complete the Rhine (+5) and Italy (+5).
- **Britain is rich at sea but small on land.** It has a modest army, the only large fleet and a trade income. It has only two marshals. On `europe-naval` it can't be reached without ships, and it can't reach anyone else without them either. Its levers are landings in Portugal, Holland, Denmark or Italy, and keeping France's transports out of the Channel.
- **Russia is large but poor.** Its income is full (8), but its land feeds little: forage is 3–4 everywhere (Muscovy 4, Lithuania and White Russia 3), so its large army can't concentrate far from home without attrition. It is far from the action and safe at the back. The "poor" is in supply and reach, not raw income. If that proves too strong, the trade/silver field (below) can go negative for Russia.
- **Austria and Prussia are the buffers.** They have solid incomes but lie between France and Russia, with long borders: Austria has Hungary (degree 8) and Prussia has Saxony and Warsaw (6). Each must choose between France and the east.
- **Spain is the weakest** (income 6, small army). It can grow cheaply into neutral Italy and Sardinia by sea, or join on France's other flank.

All numbers are a first guess, to be tuned in phase 5 by per-nation results (see the plan).

### Neutral territories

Neutral territories make the 1805 middle of Europe a set of prizes rather than player land, as in history (the Confederation of the Rhine, the Italian states, Scandinavia):

| block | territories | garrison |
|---|---|---|
| German states | Baden and the Palatinate, Bavaria, Westphalia and Hanover, Switzerland | 3, 4, 3, 5 (Swiss mountains) |
| Italian states | Naples, Papal States, Tuscany, Sardinia, Sicily | 3, 2, 2, 2, 3 |
| Scandinavia | Denmark, Norway, Sweden, Finland | 3, 2, 4, 2 |
| Ottoman Empire (when not a player) | its 8 territories | 3 each (Rumelia 5) |

Neutrals never move, reinforce or attack. A neutral territory is conquered like any other (a skirmish, or a battle against a marshal), earns a card, and counts towards regions. Neutrals have no marshals. Neutral land breaks nobody's region bonus, because it is never "complete" for anyone.

Every complete neutral region is worth +3 to +5 to whoever takes it all, so the early game is a race for the neutrals, which keeps the first rounds out of a pure France-against-everyone pile-on.

### 3–5 players

Seats drop out in this order: Spain, then Prussia, then Austria. A dropped nation becomes **neutral with doubled garrisons** (rounded up, at least 3), so its land stays a buffer rather than free income. The rest of the setup doesn't change.

| players | nations | notes |
|---|---|---|
| 6 | France, Britain, Austria, Prussia, Russia, Spain | Ottomans neutral |
| 5 | France, Britain, Austria, Prussia, Russia | the 1805–07 coalitions |
| 4 | France, Britain, Austria, Russia | Prussia neutral (as it was in 1805) |
| 3 | France, Britain, Russia | Austria and Prussia neutral; France +4 armies less (it has two fronts fewer) |
| 2 | France against a merged Coalition (Britain, Austria, Russia under one seat) | optional; the most A&A-like |

*Merging* instead of neutrals is the alternative: for example, with 4 players Prussia's land goes to Russia. It keeps the map fuller, but a merged nation holds two region bonuses from the first turn, which snowballs. Neutral is recommended. The 2-player merge is the exception, because there the sides are meant to be blocs.

### How starts are expressed: a scenario in the map file

A new optional map field holds named scenarios, and a new setup mode uses them. This is better than a separate file: the viewer and play page already load the map, so they get nation names and colours for free, and the map validator can check the scenario.

```json
"scenarios": {
  "1805": {
    "nations": [
      {"name": "France", "colour": "#2c4f9e",
       "territories": {"Île-de-France and Picardy": 6, "Brabant and Flanders": 4, ...},
       "marshals": [{"name": "Napoleon", "at": "Île-de-France and Picardy"}, ...],
       "ships": [], "income_bonus": 0},
      {"name": "Britain", "colour": "#c0392b", "income_bonus": 3,
       "ships": [{"kind": "fleet", "sea": "English Channel"}, ...], ...}
    ],
    "neutral": {"Switzerland": 5, "Bavaria": 4, ...},
    "seats": {"6": ["France", "Britain", "Austria", "Prussia", "Russia", "Spain"],
              "5": ["France", "Britain", "Austria", "Prussia", "Russia"], ...},
    "dropped": "neutral_double"
  }
}
```

- Rules: `"setup": "scenario"`, `"scenario": "1805"`. Seat *i* plays nation `seats[n][i]`, so the arena's seat rotation also rotates agents across nations. That makes agent comparisons fair on an unfair map, with no extra machinery.
- Territories are named, not numbered, so the scenario survives a map rebuild. The builder (`tools/mapbuild/configs.py`) writes the scenario into the map from a Python table, as it does for forage.
- Marshal positions, ship positions and per-nation marshal counts come from the scenario. Without one, the current rules apply (three marshals on the three largest stacks).

## 2. The `napoleonic-europe` rules preset

A named preset, so the arena, the play page and logs can say `--rules napoleonic-europe` instead of a long JSON object. It expands to an ordinary `RulesConfig`, which is what the log header records, so old tools keep working.

| rule | value |
|---|---|
| setup | `scenario` 1805 |
| cards | **fixed** |
| forage | on (map values, `start_of_turn` attrition) |
| marshals | on (scenario positions; 3 a nation, 2 for Britain) |
| battles | on (joining by choice, retreat) |
| units | on (cavalry 2, artillery 3, pursuit 2 dice at 3) |
| naval | on `europe-naval` (transport cost 1) |
| win | victory cities (section 3) |
| max rounds | 30 (adjudicated by victory points) |

### Rule interactions that don't work yet

Found by reading the engine (`game.rs`, `naval.rs`, `units.rs`). Each item gives the minimal fix.

1. **No neutral owner.** `owner` is always a seat, and `territory_count`, `alive`, stats and placements are sized by players. *Fix:* reserve owner id `num_players` for neutral. Size the per-owner arrays `np + 1`, skip the neutral in turn order, income, cards, elimination and placements, and treat it as an enemy for every adjacency test (most code already tests `owner != me`). The log's setup line marks neutral territories. This is the biggest piece of engine work in the plan, because `owner` is read everywhere. Every agent's "enemy" loops have to be checked, because some index per-player arrays by owner (`hands[owner]`, `territory_count[owner]` in greedy's elimination term).
2. **Fixed starts.** There is only random dealing (`DealAndPlace`, `DealAndRandomPlace`, `DealRegions`). *Fix:* `SetupMode::Scenario`, which reads the map's scenario (territories, armies, unit types, marshals, ships), plus a per-player `income_bonus` added in `reinforcement`.
3. **Naval cargo is untyped.** Loading drops unit types (cheapest first) and landings are all infantry. *Fix:* give `Ship` a `Kinds` cargo, use `Load { units }` like `fortify_units`, and land typed units.
4. **Marshals can't embark.** `Load` takes from the territory total and then calls `fix_units`, so an army's units can leave with the ship while the marshal stays ashore. A whole army also needs 9 transports at capacity 2. *Fix (minimal):* a marshal may board a transport in his territory and sail with it (`Load { marshal }`). His army's units load up to the group's capacity, the marshal is shown aboard, and he lands with the cargo. He can't join battles from the sea, as `rules-napoleonic.md` ("Naval hooks") already says. Also consider capacity 3 on Europe; see the decisions.
5. **Landings ignore the Napoleonic combat model.** `unload` uses the Risk `dice.blitz` even when units are on: no salvo, no types, no defending-army joining, no retreat, and the defending army overlays aren't charged by type. *Fix:* fight a landing with `units::` typed combat as an army battle with no attacker retreat. The defender keeps joining and retreat as standing rules. The landing penalty (`landing_first_round`: the defender fires a free first round, from the Napoleonic draft) fits here as a flag.
6. **The garrison cap after unloading.** An unload onto an own territory adds every unit to it, so it can raise a garrison above 6. A landing's survivors all move in. *Fix:* units beyond the cap stay aboard (own coast), or join a landed marshal's army (assault). The same spill rule as mustering would also do.
7. **Forage and upkeep at sea.** Cargo doesn't eat (fine for one turn). Upkeep already counts cargo. *Decide:* whether a marshal aboard keeps his train's forage bonus when he lands (suggest yes, so landings aren't starved at once).
8. **Agents.** Greedy's invasion plans (`greedy_invasion.rs`) count armies, not types or marshals, and they don't check the garrison cap. With the fixes above they stay legal (the engine clamps). Making them use marshals is a later agent step. hahn and wolf use naval actions only through greedy-like defaults; they'd stay legal.
9. **Neutral targets in agents.** Every agent must treat neutrals as attackable but not as a player. Elimination value, attitudes, "threat" from neutral stacks (neutrals never attack, so their armies shouldn't count as threat), cards and PEP plans (wolf) need a neutral check.

## 3. Win conditions

Total conquest of 61 territories with six unequal nations is long, and with fixed cards on Europe many games hit the turn limit. The current scoring orders turn-limit games by territories, then armies. That rewards sprawl, not the thematic goals.

**Recommended: victory cities with a round limit and sudden death.**
- A new map field `vp` marks 16 cities: Paris (Île-de-France), London (Southern England), Vienna (Austria), Berlin (Brandenburg), St Petersburg (Ingria), Moscow (Muscovy), Madrid (New Castile), Lisbon (Portugal), Amsterdam (Holland), Milan (Lombardy-Venetia), Rome (Papal States), Naples, Warsaw, Munich (Bavaria), Copenhagen (Denmark) and Constantinople (Rumelia). Capitals could count 2.
- **Sudden death:** a player holding 9 VP at the end of a round (a majority of 16, which needs several capitals) wins outright.
- **Round limit** (30): placements by VP held, then territories, then armies, which is the current tie-break with VP put first.
- **Capitals** (phase 6, from "Cities, capital and treasury" in the Napoleonic draft): losing your capital halves income and stops mustering until it's retaken.

**Fit with the result scoring:**
- `GameResult` already holds ordered `placements`. Add `EndReason::Victory` with a `winner`, and order turn-limit placements by VP.
- In `arena::summarise`, a Victory game counts as decisive, like Conquest. Then `draw_score` scores only true turn-limit games as draws, and `decisive_score` includes sudden-death wins.
- Mean placement score stays the headline number. Seat rotation makes it fair across nations.
- Elimination still ends a seat, and conquest still wins.

Alternatives considered:
- **Capitals only** (capture all enemy capitals): simple, but with 6 players it's almost as slow as conquest.
- **Per-nation objectives** (A&A style: France wins by holding Paris plus 3 foreign capitals; Britain by surviving with its fleets ahead): very thematic. But it needs per-nation tuning and makes agent goals nation-specific. It can be a later variant on top of VP.

## 4. Theme you could add cheaply

- **Nation names and colours** from the scenario. The log `setup` line gets `nations: [{name, colour}]`, and the viewer and play page use them for the legend, the seat labels and the `--seat-N` CSS variables (`viewer/js/colors.js` already goes through CSS variables, so this is an override per log). Suggested colours: France blue `#2c4f9e`, Britain red `#c0392b`, Austria ochre `#d8b04a` (white won't show on the map), Prussia slate `#3b4650`, Russia green `#2e7d4f`, Spain gold `#e2a13b`, Ottomans teal `#1f8a8a`, neutral grey.
- **Marshal names** from the scenario. The engine keeps ids, and the log's marshals snapshot gets a `name`. Show them in the army badge ("Davout ⚔12: 8i 2c 2a") and in action text ("Davout marches on Saxony"). When a marshal is killed, the next one in a short per-nation reserve list takes his place (France: Ney, Soult, Lannes, Murat, Bernadotte).
- **Territory names** are already historical (Île-de-France and Picardy, Westphalia and Hanover). Add city names to the VP territories (shown as a star and a city label).
- **Event text:** "the Grande Armée takes Vienna", "Britain lands in Portugal". These are templates in the viewer's action log, keyed on event plus nation.
- **Year and season:** round *r* is shown as spring/autumn 1805 + r/2. That fits the optional winter rule (`winter_every`).

## 5. Phased implementation plan

Each phase is small, with its own measure. The golden logs must stay unchanged unless a phase says otherwise.

| phase | work | measured by |
|---|---|---|
| 0 (done, default flip pending) | Greedy's play on Europe: `compact_weight` (and `attack_threshold` 0.7) fixes its scattered territory; engine fix for typed landings (`docs/notes.md`, "Greedy on Europe") | greedy vs wolf/hahn on both Europe maps, controls on twin-seas and gen-1-42 |
| 1 | Neutral owner (engine, logs, viewer); `SetupMode::Scenario`; scenario field in the map and builder; `income_bonus`; starting ships and marshal positions | unit tests: setup matches the scenario, neutrals never act, golden logs unchanged; 6 greedy on 1805 play to the end legally |
| 2 | `napoleonic-europe` preset (arena, play page); nation names, colours and marshal names in logs, viewer and play page | viewer tests; the play page shows nations; a 6-player sample log in `viewer/samples` |
| 3 | Victory cities: `vp` map field, sudden death, VP tie-break, `EndReason::Victory`, arena scoring | turn-limit rate and game length (target: most games decided by round 30); per-nation VP curves |
| 4 | Naval × Napoleonic: typed cargo, marshals embark, typed landings, the garrison cap on unload, the landing flag | engine tests; on `europe-naval`, attempted and successful invasions of Britain per 100 games (target: possible but rare, about 5–20%) |
| 5 | Balance pass: tune armies, income bonuses and garrisons | per-nation mean placement with 6 greedy and with a mixed field (target: each nation within 0.35–0.65; France the favourite but under 0.65) |
| 6 | Capitals (income halved, no muster), then treasury and mercenaries (which replace escalating cards) | games with a capital lost; comebacks (`tools/fun_stats.py`) |

## Decisions for the user

1. **Sixth nation:** Spain (recommended; Ottomans neutral) or the Ottomans (Spain neutral)? Or both, for a 7-player variant?
2. **Smaller games:** dropped nations become neutral with doubled garrisons (recommended), or merge into a neighbour? Should there be a 2-player France against the Coalition variant?
3. **Win condition:** victory cities with sudden death at 9 of 16 and a 30-round limit (recommended)? Should capitals count 2?
4. **Britain's economy:** a per-nation `income_bonus` (+3 trade, +1 Spanish silver), or only map-based income with bigger starting fleets?
5. **Russia "poor":** leave its income at 8 and rely on poor forage and distance (recommended), or a negative income bonus?
6. **Marshals at sea:** may a marshal embark with his army (recommended, phase 4)? Raise transport capacity to 3 on Europe, so an army needs 6 transports rather than 9?
7. **Neutral representation:** a reserved owner id in the engine (recommended), or an extra passive seat that never moves? The passive seat is less engine work, but it shifts seat counts, turn order and every per-seat statistic.
8. **Greedy's defaults:** make `compact_weight=1, attack_threshold=0.7` the default? It is better on every map and rule set measured (`docs/notes.md`, "Greedy on Europe"). It changes the golden logs, MCTS's rollouts and the `difficulty` branch's calibration, so it's best done after that branch merges.
