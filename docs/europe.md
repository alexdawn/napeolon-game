# Napoleonic Europe: nations, starts and the `napoleonic-europe` preset (design)

Status: **design, with the user's decisions of 2026-11-28 applied.** The decisions are recorded on master in `plan.md`, "Europe ruleset: decisions and playtest questions". Most are provisional until playtesting. Nothing here is implemented yet, except greedy's phase 0 (section 5). The questions still open are at the end.

The game is played on `europe-naval`: 61 territories, 10 regions and 13 seas, with Britain cut off by sea. It is asymmetric like Axis & Allies: the nations start unequal in land, armies and fleets, and every nation should still have a real chance. Earlier decisions by the user:
- Region-based starts.
- Fixed cards (escalating is dropped until mercenaries replace it).
- An invasion of Great Britain must be possible.
- Asymmetric maps, but contestable.

`europe-napoleonic` (the same land without seas) stays as a land-only test map. There, sea-zone income is attached to port territories instead (section 1, "Sea-zone income").

## 1. Nations and starts (around 1805)

### Seven nations

The five great powers plus **Spain and the Ottoman Empire** (decision 1), so the full scenario has **7 players**. A **6-nation variant** for playtesting makes one of Spain or the Ottomans neutral (see the open questions). **Every nation is always played** (decision 2): agents fill every seat without a human, so there are no special rules for fewer players.

Starting territories use the existing territories, as whole regions where history allows. Base income is `max(3, territories / 3)` plus region bonuses, plus the sea-zone income and the Russian penalty below. **There are no flat income bonuses** (decision 4): all extra income is something another player can take.

| nation | territories (count) | complete regions | land income | sea / other | land armies | ships (europe-naval) | marshals (start) |
|---|---|---|---|---|---|---|---|
| **France** | the 7 of France; Brabant and Flanders, Holland, Piedmont, Lombardy-Venetia (11) | France (+6) | **9** | | 38 | 1 fleet (Bay of Biscay) | Napoleon (Île-de-France), Davout (Brabant), Masséna (Lombardy) |
| **Britain** | the British Isles (5) | British Isles (+2) | 5 | **+3** from 3 trade zones | 16 | 4 fleets (Channel 2, North Sea 1, North Atlantic 1), 2 transports (Channel) | Wellington (Southern England), Moore (Northern England); 2 marshals |
| **Austria** | Austria, Bohemia, Hungary, Illyria, Transylvania (5) | Habsburg Lands (+4) | 7 | | 30 | | Archduke Charles (Austria), Mack (Bohemia), Archduke John (Illyria) |
| **Prussia** | Brandenburg, East Prussia, Pomerania and Posen, Saxony (ally), Silesia, Warsaw (6) | Prussia and Poland (+5) | 8 | | 24 | | Brunswick (Brandenburg), Blücher (Pomerania), Hohenlohe (Saxony) |
| **Russia** | the 7 of the Russian Empire (7) | Russian Empire (+5) | 8 | **−2** until lifted | 34 | 1 fleet (Baltic) | Kutuzov (White Russia), Bagration (Lithuania), Bennigsen (Kyiv) |
| **Spain** | the 6 of Iberia and Morocco, Portugal included (6) | Iberia (+2) | 5 | **+1** from 1 trade zone | 18 | 2 fleets (Iberian Atlantic, Western Mediterranean) | Castaños (Andalusia), Blake (León), Palafox (Aragon) |
| **Ottomans** | the 8 of the Ottoman Empire (8) | Ottoman Empire (+5) | 8 | | 26 | 1 fleet (Aegean) | Mustafa Bayraktar (Rumelia), Kör Yusuf Pasha (Anatolia), Ali Pasha (Albania) |
| neutral | see below (13) | | | | about 3 a territory | | |

Totals at the start: France 9, Britain 8, Austria 7, Prussia 8, Russia 6, Spain 6, Ottomans 8.

How the asymmetry comes out:
- **France is strong and central.** It has the best land income, the most armies, three good marshals and the richest forage (the Paris basin and Flanders at 7). It borders every nation except Russia and the Ottomans. Its natural growth is into the neutral German and Italian states, which complete the Rhine (+5) and Italy (+5).
- **Britain is rich at sea but small on land.** It has a modest army, the largest fleet and only two marshals. Three of its 8 income come from sea zones that a French or Spanish fleet can take away. It can't be reached without ships, and it can't reach anyone without them. Its levers are landings in Portugal, Holland, Denmark or Italy, and keeping enemy fleets out of its trade zones.
- **Russia is large but poor.** A penalty of −2 (below) offsets its safe position at the edge of the map. Its land feeds little too: forage is 3–4 everywhere, so a big army can't concentrate far from home without attrition.
- **Austria and Prussia are the buffers.** They have solid incomes but lie between France and Russia, with long borders: Austria has Hungary (degree 8), Prussia has Saxony and Warsaw (6).
- **Spain is the weakest** (6). It can grow cheaply into neutral Italy and Sardinia by sea, or fight on France's other flank. Its silver is at sea and can be taken.
- **The Ottomans are large and peripheral.** They face Russia and Austria in the Balkans, and their Aegean fleet threatens Russia's warm-water ambitions.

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
- **When it's checked:** at the start of the owner's turn, together with income, so a raid has to hold the zone through the victim's next turn to cost it anything.
- **On `europe-napoleonic`** (no seas), the same income goes to whoever holds a port territory: Southern England 1, Northern England 1, Scotland 1, Andalusia 1.
- **Agents:** greedy's fleet jobs and the learned evaluation don't know about trade zones yet. A first step is to value a fleet in an enemy trade zone at the income it moves (a "raid" job for `greedy_naval`).

### Russia's penalty and how it lifts

Russia starts with **−2 income** (decision 5). The penalty **lifts for good** at the start of a Russian turn when either of these holds:
- **A warm-water port:** Russia holds Rumelia (Constantinople), or Moldavia together with Wallachia (the Danube mouths). Crimea doesn't count; it's Russian from the start.
- **A western gain:** Russia holds Warsaw.

**Reforms** (the penalty lifts at round 15 regardless) is the third candidate. All three are scenario options (`lift_by`), so playtests can try each one alone. The recommended start is the two territorial triggers without reforms, because they give Russia a reason to move south or west rather than wait.

### Neutral territories

The 1805 middle of Europe is a set of prizes rather than player land, as in history:

| block | territories | garrison |
|---|---|---|
| German states | Baden and the Palatinate, Bavaria, Westphalia and Hanover, Switzerland | 3, 4, 3, 5 (Swiss mountains) |
| Italian states | Naples, Papal States, Tuscany, Sardinia, Sicily | 3, 2, 2, 2, 3 |
| Scandinavia | Denmark, Norway, Sweden, Finland | 3, 2, 4, 2 |

Neutrals use a **reserved neutral owner** (decision 7; section 2, item 1). They never move, reinforce or attack, and have no marshals, ships, cards or placement. A neutral territory is conquered like any other (a skirmish, or a battle against a marshal), earns a card, and counts towards regions. Conquering the last neutral territory eliminates nobody. Each neutral block is a whole region worth +3 to +5, so the first rounds are a race for the neutrals, not a France-against-everyone pile-on.

In the 6-nation variant, the dropped nation's land is neutral with doubled garrisons (rounded up, at least 3).

### How starts are expressed: a scenario in the map file

A new optional map field holds named scenarios, and a new setup mode uses them. The viewer and play page already load the map, so they get nation names and colours for free, and the map validator can check the scenario.

```json
"scenarios": {
  "1805": {
    "nations": [
      {"name": "France", "colour": "#2c4f9e",
       "territories": {"Île-de-France and Picardy": 6, "Brabant and Flanders": 4, ...},
       "marshals": [{"name": "Napoleon", "at": "Île-de-France and Picardy"}, ...],
       "ships": [{"kind": "fleet", "sea": "Bay of Biscay"}]},
      {"name": "Russia", "colour": "#2e7d4f", ...,
       "income_penalty": {"amount": 2, "lift_by": {"hold_any": [["Rumelia"], ["Moldavia", "Wallachia"], ["Warsaw"]], "round": null}}}
    ],
    "trade_zones": {"English Channel": 1, "North Sea": 1, "North Atlantic": 1, "Iberian Atlantic": 1},
    "trade_ports": {"Southern England": 1, "Northern England": 1, "Scotland": 1, "Andalusia": 1},
    "neutral": {"Switzerland": 5, "Bavaria": 4, ...},
    "seats": {"7": ["France", "Britain", "Austria", "Prussia", "Russia", "Spain", "Ottomans"],
              "6": ["France", "Britain", "Austria", "Prussia", "Russia", "Spain"]},
    "dropped": "neutral_double"
  }
}
```

- Rules: `"setup": "scenario"`, `"scenario": "1805"`. Seat *i* plays nation `seats[n][i]`, so the arena's seat rotation also rotates agents across nations. That makes agent comparisons fair on an unfair map, with no extra machinery.
- Territories are named, not numbered, so the scenario survives a map rebuild. The builder (`tools/mapbuild/configs.py`) writes the scenario into the map from a Python table, as it does for forage. `trade_zones` apply on maps with seas and `trade_ports` on maps without.
- Marshal positions, ship positions and per-nation marshal counts come from the scenario. Without a scenario, the current rules apply (three marshals on the three largest stacks).

## 2. The `napoleonic-europe` rules preset

A named preset, so the arena, the play page and logs can say `--rules napoleonic-europe` instead of a long JSON object. It expands to an ordinary `RulesConfig`, which the log header records, so old tools keep working.

| rule | value |
|---|---|
| map | `europe-naval` |
| setup | `scenario` 1805, 7 players (6 for the variant) |
| cards | **fixed** |
| forage | on (map values, `start_of_turn` attrition) |
| marshals | on (scenario positions; 3 a nation, 2 for Britain); marshals embark with their armies |
| battles | on (joining by choice, retreat) |
| units | on (cavalry 2, artillery 3, pursuit 2 dice at 3) |
| naval | on (transport cost 1); trade zones; ships move in groups |
| win | victory cities (section 3) |
| max rounds | 30 (adjudicated by victory points) |

### Rule interactions that don't work yet

Found by reading the engine (`game.rs`, `naval.rs`, `units.rs`). Each item gives the minimal fix.

1. **No neutral owner** (decided: a reserved owner). `owner` is always a seat, and `territory_count`, `alive`, stats and placements are sized by players. *Fix:* a constant `NEUTRAL = 255` owner.
   - Skip it in turn order, income, cards, elimination and placements, and treat it as an enemy in every adjacency test (most code already tests `owner != me`).
   - Guard every place that indexes a per-player array by owner: greedy's elimination term (`territory_count[owner]`, `hands[owner]`), stats, features, attitudes, viewer colours and the play page.
   - Neutral stacks don't count as threat, because neutrals never attack.
   - The log's setup line marks neutral territories.
   - This is the biggest piece of engine work in the plan.
2. **Fixed starts and scenario income.** There is only random dealing (`DealAndPlace`, `DealAndRandomPlace`, `DealRegions`). *Fix:* `SetupMode::Scenario`, which reads the map's scenario (territories, armies, unit types, marshals, ships). `reinforcement` adds trade-zone income (or trade ports) and Russia's penalty with its lift check, and logs both as parts of the income.
3. **Naval cargo is untyped.** Loading drops unit types (cheapest first) and landings are all infantry. *Fix:* give `Ship` a `Kinds` cargo, use `Load { units }` like `fortify_units`, and land typed units.
4. **Marshals embark** (decided). `Load` takes from the territory total and then calls `fix_units`, so an army's units can leave with the ship while the marshal stays ashore. *Fix:* `Load { marshal }` boards a marshal and his army onto the transports of a group in his territory's sea, up to their capacity. The marshal is aboard, sails with the group and lands with the cargo. He can't join battles from the sea (as "Naval hooks" in `rules-napoleonic.md` says), and he keeps his train once landed. An army of 18 needs 9 transports at capacity 2 (see the open questions).
5. **Ships move one at a time** (decided: groups). Combat starts as each fleet enters a sea, so a group arriving ship by ship fights piecemeal. *Fix, to settle in phase 4:* an engine action `MoveShips { ships, to }` that moves a group with shared movement (the group's smallest moves left) and fights as one side, all its fleets together. Joining and splitting are free orders between moves. The UI moves groups by default and keeps per-ship moves. The single-ship `MoveShip` stays for agents and old logs.
6. **Landings ignore the Napoleonic combat model.** A landing is fought as a fight to the end: no salvo and no defending-army joining or retreat. (Unit types are now respected: see section 5, phase 0.) *Fix:* fight a landing as a typed army battle in which the attacker can't retreat. The defender keeps joining and retreat as standing rules. The landing penalty (`landing_first_round`: the defender fires a free first round, from the Napoleonic draft) fits here as a flag.
7. **The garrison cap after unloading.** An unload onto an own territory adds every unit to it, so it can raise a garrison above 6. A landing's survivors all move in. *Fix:* units beyond the cap stay aboard (own coast), or join a landed marshal's army (assault).
8. **Agents.**
   - Greedy's invasion plans (`greedy_invasion.rs`) count armies, not types or marshals, and they don't check the garrison cap. With the fixes above they stay legal, because the engine clamps.
   - Making the plans use marshals, ship groups and trade zones is a later agent step.
   - hahn and wolf use naval actions only through greedy-like defaults, so they stay legal.
9. **More seats.** Seven players make a round 7 player-turns. Greedy and wolf don't mind; MCTS looks less far ahead for the same iterations. Turn-limit adjudication and the learned evaluation (trained on up to 6 seats) need checking at 7.

## 3. Win conditions

Total conquest of 61 territories with seven unequal nations is long, and the current turn-limit order (territories, then armies) rewards sprawl, not the thematic goals.

**Victory cities with a round limit and sudden death** (capitals count 1 VP like any other city: decision 3):
- A new map field `vp` marks 16 cities: Paris (Île-de-France), London (Southern England), Vienna (Austria), Berlin (Brandenburg), St Petersburg (Ingria), Moscow (Muscovy), Madrid (New Castile), Lisbon (Portugal), Amsterdam (Holland), Milan (Lombardy-Venetia), Rome (Papal States), Naples, Warsaw, Munich (Bavaria), Copenhagen (Denmark) and Constantinople (Rumelia).
- **Sudden death:** a player holding 9 VP at the end of a round wins outright.
- **Round limit** (30): placements by VP held, then territories, then armies, which is the current tie-break with VP put first.
- **Capitals** (phase 6, from "Cities, capital and treasury" in the Napoleonic draft): losing your capital halves income and stops mustering until it's retaken. Revisit capital VP only if testing shows capitals are ignored.

**Fit with the result scoring:**
- `GameResult` already holds ordered `placements`. Add `EndReason::Victory` with a `winner`, and order turn-limit placements by VP.
- In `arena::summarise`, a Victory game counts as decisive, like Conquest. `draw_score` then scores only true turn-limit games as draws, and `decisive_score` includes sudden-death wins.
- Mean placement stays the headline number. Seat rotation makes it fair across nations.

Per-nation objectives (A&A style) remain a possible later variant on top of VP.

## 4. Theme you could add cheaply

- **Nation names and colours** from the scenario.
  - The log `setup` line gets `nations: [{name, colour}]`.
  - The viewer and play page use them for the legend, the seat labels and the `--seat-N` CSS variables (`viewer/js/colors.js` already goes through CSS variables, so this is an override per log).
  - Colours: France blue `#2c4f9e`, Britain red `#c0392b`, Austria ochre `#d8b04a`, Prussia slate `#3b4650`, Russia green `#2e7d4f`, Spain gold `#e2a13b`, Ottomans teal `#1f8a8a`, neutral grey.
- **Marshal names** from the scenario.
  - The engine keeps ids, and the log's marshals snapshot gets a `name`, shown in the army badge ("Davout ⚔12: 8i 2c 2a") and in action text.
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
| 1 | Neutral owner (engine, logs, agents, viewer, play page); `SetupMode::Scenario`; the scenario field in the map and builder; starting ships and marshal positions; trade-zone and trade-port income; Russia's penalty and its lifts | unit tests (setup matches the scenario; neutrals never act; control and income cases; the penalty lifts); golden logs unchanged; 7 greedy on 1805 play to the end legally |
| 2 | The `napoleonic-europe` preset (arena, play page); nation names, colours and marshal names in logs, viewer and play page | viewer tests; the play page shows nations; a 7-player sample log in `viewer/samples` |
| 3 | Victory cities: `vp` map field, sudden death, VP tie-break, `EndReason::Victory`, arena scoring | turn-limit rate and game length (target: most games decided by round 30); per-nation VP curves |
| 4 | Naval with the Napoleonic rules: typed cargo, marshals embark, ship groups (`MoveShips`, combined fleet battles, join and split), typed landings as battles, the garrison cap on unload, the landing flag | engine tests; on `europe-naval`, invasions of Britain attempted and succeeded per 100 games (target: possible but rare, about 5–20%); trade income moved by raids |
| 5 | Balance pass: tune armies, garrisons, trade amounts and Russia's penalty; 6- and 7-nation games | per-nation mean placement with 7 greedy and with a mixed field (target: every nation within 0.35–0.65) |
| 6 | Capitals (income halved, no muster), then treasury and mercenaries (which replace escalating cards) | games with a capital lost; comebacks (`tools/fun_stats.py`) |

## Decisions (user, 2026-11-28) and what's still open

Decided, provisionally until playtesting (full text in `plan.md` on master):
1. Seven nations, with Spain and the Ottomans both in.
2. Agents fill every nation that has no human, so there are no rules for fewer players.
3. Capitals count 1 VP.
4. No flat income bonuses: trade comes from sea zones.
5. Russia gets a small penalty that can be lifted.
6. Marshals embark, and ships move in groups.
7. Neutrals use a reserved owner.

Still open (proposals above; to settle in playtesting or when the phase starts):
- **Trade-zone control:** is "at least one fleet, no other player's fleet" right? Is it right that the captor gains the income (with a port on the zone)? Are the amounts (1 a zone; Britain 3, Spain 1) right? Should the Baltic and Aegean become trade zones too?
- **Russia's lift:** start with Rumelia, Moldavia with Wallachia, or Warsaw (recommended), and test reforms at round 15 separately. Is −2 the right size?
- **6-nation variant:** which of Spain or the Ottomans becomes neutral?
- **Transport capacity on Europe:** 2 (an army of 18 needs 9 transports) or 3 (6 transports)?
- **Combined fleet battles** for ship groups (recommended), to settle in phase 4.
- **Sudden death** at 9 of 16 VP, and the 30-round limit, to playtest with 7 players.
- **Greedy's defaults:** flip to `compact_weight=1, attack_threshold=0.7` (better on every map and rule set measured; `docs/notes.md`, "Greedy on Europe")? It changes the golden logs, MCTS's rollouts and the `difficulty` branch's calibration, so it's best done after that branch merges.
