Idea is to start with something simple like Risk.

Compare the approaches of using:
* python
* js for a nice web friendly UI
* godot for a full game engine


The minimal risk like game, should support 0-1 human players and a number of AI players. The framework should support different types of AI or same ones with different parameters, and some contest scoring mechanism to compare A.I. and tune their parameters. The game must be runnable headless to play A.I. tournaments at max speed. There should be more than one map to prevent over fitting to the standard map, ideas for other map:
* classic risk board
* UK historic counties
* US states
* Medieval japanese provinces

Keep it simple as once the A.I. is developed we'd be looking to broaden the mechanics to something like the Shogun board game (Milton Bradley Gamemaster series, 1986, later Samurai Swords / Ikusa — the one that inspired Shogun: Total War) or Axis and Allies.

https://triplea-game.org/

The problem with the genre is always the A.I. I've previously worked on the problem see the github repo: https://github.com/alexdawn/risk

Especially for games with a naval element, AI always struggled with the organisation build up and execution of naval invasions, or for properly committing small number of units to the far flung corners of the map. You'd often see that in turn based games naval transports keep moving back and forth as the best option calculated keeps flip flopping. Solutions to experiment with:

* divide and conquer, instead of running one solver for all of a players units, divide them into theatres each with a different strategic objective, each agent solver will only work in it's area and will then have to bid for resources/transfers from a coordinator by presenting cost/benefit scores
* some kind of multi-turn plan that has a penalty applied it is drastically altered. I.e. a transport ship if halfway to the destination it should not uncommit
* Some kind of strategy layer, the solver heuristics will need tweaking depending on how much risk is there is. I.e. is the player in a good position resource wise where they can play defensive and build up, or are they in a tactically good position but a strategically weak one and have to play riskier and more aggressively to improve their condition before it gets even worse.

The main lessons learn from that is instead of having to simulate or estimate combat, markov chains and a transition matrix can precompute the odds of all outcomes from a battle. The intent was to lead on to something using Monte Carlo Tree search.

neural net and evolutionary approaches were discounted as they risk being too heavily tuned for a single map to be generalisable or too expensive to run and get parameters, the approach needs to be general and flexible enough for different maps and game rules. Unless I've missed something I'm not sure how to convert game state and action cleanly into a input/output layer of a neural net especially not when the map could vary.

---

# Techniques to evaluate

The options below combine multiplicatively. The architecture section is designed so each one is a swappable component, and the roadmap orders them so each step can be compared against the last, holding everything else fixed.

## Multiplayer search (3–6 sides)

The old repo's minimax is 2-player. Options, all of which should share one search skeleton (see "multiplayer backup policy" below):

* **MaxN** — each player maximises their own entry in a score *vector*. Poor pruning.
* **Paranoid** — everyone else is a coalition against me. Deep search, overly timid play.
* **Best-Reply Search (BRS)** (Schadd & Winands 2011) — opponents collectively get one move (the strongest any of them has). Often beats both in multiplayer board games.
* **MCTS with vector rewards** — natural fit for the planned move to MCTS.
* **Scalarised score** — e.g. `my_value - max(others)` or rank-based reward, to model leader-bashing.

Multiplayer-only issues to design for: kingmaking, attacking the leader, implicit coalitions (ignore a neighbour while both fight a third), and stalemates (headless games need a turn limit plus an adjudication score).

## Chance

* **Expectimax / \*-minimax (Star1, Star2)** — explicit chance nodes with pruning.
* **Chance-node bucketing** — collapse a battle's many outcomes into 3–5 buckets (decisive win / narrow win / stalemate / loss) weighted by the Markov absorbing-state probabilities, to keep trees tractable.
* **Conquest-chain odds** — a dynamic programme over the battle matrix: P(conquer A→B→C leaving 1 behind each step) and expected survivors. This is the quantity the attack phase actually needs.
* **Risk-sensitive objectives** — optimise P(eventually win) rather than expected material (this alone makes leaders cautious and trailers bold), or use a utility with a risk parameter (concave = risk averse, convex = risk seeking) or a quantile/CVaR. The strategy layer's job becomes setting that parameter. `calculate_expected_remainder` already returns the variance needed.
* Multi-unit-type combat (A&A, Shogun's bowmen/gunners/spearmen/swordsmen) makes the Markov state space much larger: compare exact (where small), Monte Carlo simulation (TripleA's approach), and cached/approximated tables.

## Combinatorial turns (large action space)

One turn is many micro-actions; naive search drowns.

* **Online Evolutionary Planning** (Justesen et al.) — evolve whole-turn action sequences *within* a decision; no offline training, so no map overfitting.
* **NaïveMCTS / combinatorial bandits** (Ontañón, microRTS) — per-unit/per-territory choices as a combinatorial arm.
* **Portfolio / script-based search** (Churchill) — search over a handful of high-level scripts ("consolidate", "blitz continent", "defend border") instead of raw moves. Fits the theatre idea.
* **Progressive widening + heuristic priors** — PUCT-style selection with the prior from a heuristic rather than a neural net.

## Map analysis & logistics (naval invasions, far-flung units, flip-flopping)

* **Influence maps** — propagate strength/threat over the graph; map-agnostic.
* **Automatic theatre detection** — chokepoints, articulation points, community detection / spectral clustering, so theatres are derived from any map rather than hand-authored.
* **Reinforcement as min-cost flow** — move supply to demand over the graph, sea lanes as capacitated edges.
* **Persistent operations** — plan objects with a state machine (assemble → embark → transit → land), optionally HTN (hierarchical task network) planning.
* **Coordinator auctions** — the theatre bidding idea is a contract-net / combinatorial-auction problem; needs reserve prices and commitment costs.
* Flip-flopping is a *horizon* problem: a one-turn evaluation sees two plans as near-equal, so noise picks differently each turn. Two complementary fixes: **hysteresis** (penalty for changing plan) and **progress shaping** (evaluation credits "transport loaded and halfway there", e.g. distance-discounted value of the objective).

## Tuning & evaluation

* Tuning ~10 heuristic weights with **CMA-ES, SPSA or Bayesian optimisation (Optuna)** is cheap and is not neuroevolution; it won't overfit if every evaluation spans all maps.
* **Procedural map generator** (random planar graphs, clustered "continents", bonuses) — strongest guard against overfitting; also tests auto-theatre detection.
* **Variance reduction** — duplicate games (same seed, rotated seats), common random numbers, seat-order balancing.
* **Ratings** — TrueSkill / Plackett–Luce / Bradley–Terry for multiplayer placements; **SPRT** (as used by chess engine testing) to stop a head-to-head once significant.

## Evaluation function (first version done: see docs/notes.md, "Learned evaluation")

MCTS rollouts stop about 4 turns ahead and score the position with `evaluate` (`crates/ai/src/mcts.rs`): equal-weight shares of territory, armies and income. Runs D and F show this is the bottleneck. With no rollout, MCTS is no better than greedy; every extra rollout turn helps, because the rollouts make up for the evaluation; more iterations don't help; and `eval=regions` alone gains about 4 SE. The shares can't tell 40 armies on a chokepoint from 40 spread thinly, 5/6 of a continent from 5 scattered territories, an opponent about to complete a bonus, a weak player whose cards are there for the taking, or the escalating card counter.

**Candidate features** (all map-independent, most already computed by greedy):
- Region progress: closeness to completing a bonus, plus a penalty when an opponent is close (`eval=regions` covers part of this).
- Border security: armies on frontier territories relative to the adjacent enemy armies (the Wolf-style border score).
- Threat / vulnerability: territories an enemy could take next turn, from the battle-odds table.
- Elimination opportunity: a weak, reachable opponent who holds cards.
- Expected next income: territory bonus + region bonuses + expected card value; the card counter under escalating rules.
- Naval: transports that can reach undefended coasts (progress shaping, see the map analysis section).

**Learning the weights from logged games.** Features describe a *position*, not an agent's reasoning, so they can be measured afterwards on games where no agent used them:
1. Replay logs and snapshot the board every few turns.
2. Compute every player's features at each snapshot.
3. Label each (snapshot, player) row with whether that player eventually won.
4. Fit logistic regression: P(win | features). A feature's weight is how much it predicts the outcome *beyond the other features*; an uninformative one goes to about zero.

Caveats:
- The data only covers positions our agents reach, so mix agents (greedy, MCTS, aggressive, random) for variety.
- Correlation is enough here: the search needs a predictor of the outcome, not a cause.
- Snapshots from the same game aren't independent, so hold out whole games when checking accuracy.
- The labels are noisy because the dice matter a lot; use plenty of games.

**Then TD learning** (as in Wolf's Risk thesis, from memory): train each position's value towards the value a few moves later instead of the final result. It uses the same features and logs, with less dice noise. After that comes CMA-ES/SPSA tuning by tournament play, and later a GNN value function (see below).

**Success criteria.**
- `rollout_turns=0` with the new evaluation beats greedy (the old evaluation only ties).
- More iterations now help.
- P with the new evaluation beats P head-to-head (2 vs 2).
- Bonus: shorter rollouts (about 90% of search cost) at equal strength.

## Opponent dynamics and diplomacy

**Implemented (branch `attitudes`):** attitudes (reciprocity measured as ΔP(win)), personalities, leader pressure and human difficulty levels; see docs/attitudes.md. The paragraphs below are the original plan.

Behaviour between players breaks into three parts. Each lives in a different component.

1. **Position features (evaluation).** Things visible on the board right now:
   - The leader gap: being a strong second while the top two fight is good.
   - Whether an opponent is engaged elsewhere: their armies face a third player, not me.
   - Pairwise threat: who borders whom, and with how many armies.
   - A threat or leader-bashing term: the scalarised `my_value - max(others)` or rank-based rewards above.

   These need no memory, so they go in the evaluation and can be learned from logs like any other feature.
2. **History (opponent model).** Who attacked whom recently, broken implicit truces, and grudges. This is state the engine doesn't keep: a per-agent record of pairwise aggression, decayed over time and built from observed events. It feeds a feature like "how hostile is P2 to me", and it shapes **how the search predicts opponents**. Rollouts currently assume every opponent plays greedy. An opponent model would bias that player's rollout policy (or PUCT prior) towards attacking whoever has been attacking them.
3. **Strategy (personality / diplomacy layer).** Deliberate choices such as not antagonising a strong neighbour, tit-for-tat retaliation, or an implicit truce with one neighbour while both fight a third. These set the objective rather than the search: the risk parameter, how hard to target the leader, and per-player hostility weights. Implemented as weights the search optimises, not hard-coded moves.

**Caveat:** reciprocity only pays if the opponents respond to it. All current agents are memoryless (greedy and MCTS ignore history), so tit-for-tat or "don't provoke" can't win anything against them: provoking a memoryless agent costs nothing. To test this layer we need at least one history-aware opponent, such as a "retaliator" heuristic agent that targets whoever last attacked it, and human players. Against those, an agent with an opponent model should beat one without. Explicit diplomacy (proposed truces, card deals) is a separate negotiation problem, out of scope until the rules support communication.

## Neural nets on variable maps (deferred)

**Graph neural networks** answer the input/output question: territories are nodes with features (owner, armies, production…), adjacency is edges, and the same network runs on any map, emitting per-node / per-edge action scores. Still deferred on cost; a cheaper first step would be a GNN used only as a value function inside search.

## Hidden information (later)

Risk already has a small hidden element — card hands (count public, types hidden) — a good testbed. Shogun adds sealed bids (turn order, ninja, ronin), which are *simultaneous* decisions rather than fog of war.

| Approach | Effect on behaviour |
|---|---|
| Plug in the mean | Miscalibrated: uncertainty pulls win probabilities toward 50%, so it is overconfident in favourable attacks and too timid about long shots |
| Worst case | Hesitant, turtles |
| Best case / last seen | Reckless |
| Determinization (PIMC): sample N consistent states, solve each, vote | Mostly calibrated; never scouts, bluffs or conceals (assumes everyone sees everything) |
| ISMCTS (Cowling et al. 2012) | Fixes strategy fusion |
| Belief tracking (particle filter / per-territory distributions widening with time since last seen) | Supplies the samples to the above |

Hidden information doesn't inherently make an AI bolder or more hesitant — the aggregation method does. Sample honestly, then apply the explicit risk parameter. Sealed bids are best handled as small simultaneous games (discretised bid levels, regret matching / CFR-style or sampled best response).

---

# Architecture for AI exploration

## Goals

1. Any agent plays any ruleset on any map through one interface.
2. Agents are built from interchangeable components so a single component can be ablated (e.g. same MCTS, different multiplayer backup).
3. Headless, deterministic, parallel tournaments at max speed.
4. Logs are replayable and separate from visualisation.
5. The core can later be embedded in a real game (web and/or Godot).

## Layers

```
 map + ruleset data (JSON/TOML)
          │
 ┌────────▼─────────┐
 │ Engine / forward │  GameState, Rules, chance nodes, observations
 │ model            │
 └────────┬─────────┘
          │  Agent interface (observation in, action out)
 ┌────────▼─────────┐
 │ AI component     │  evaluators, battle oracles, search skeletons,
 │ library          │  backup policies, rollouts, planners
 └────────┬─────────┘
          │  agents built from config
 ┌────────▼─────────┐
 │ Arena            │  scheduler, seeds, parallel runner, results store
 └────────┬─────────┘
          │  game logs, results, decision traces
 ┌────────▼─────────┐
 │ Analysis / viz   │  ratings, dashboards, replay viewer, tuner
 └──────────────────┘
```

### 1. Engine / forward model

* `GameState`: compact, cheap to clone, hashable (Zobrist) for transposition tables.
* `Rules` interface (generic so Risk / naval Risk / Shogun / A&A-lite are separate implementations):
  * `decision(state)` → whose decision and what kind: `Single(player)`, `Simultaneous(players)` (sealed bids — needed for Shogun, so present from day one), or `Chance`.
  * `legal_actions(state, player)`
  * `apply(state, action)`
  * `chance_outcomes(state)` → `[(outcome, probability)]`, so search can **enumerate, bucket or sample**. Battles resolve through a pluggable battle oracle (dice simulation or Markov table — must be statistically identical; test this).
  * `is_terminal`, `result` (placements/score vector), with turn limit + adjudication.
* `observe(state, player)` → `Observation`. Identity for now, but agents only ever receive observations, so hidden information later doesn't require changing every agent.
* Canonical actions are **micro-actions** (one deploy, one attack, one move). Macro-actions/scripts live in the AI layer and compile down to micro-actions.

### 2. Agent interface

```
Agent
  new_game(game_config, seat)
  act(observation, legal_actions, budget) -> action      # or a bid for Simultaneous
  notify(event)                                          # see others' actions / outcomes
  end_game(result)
```

* Agents are stateful (needed for persistent plans / commitment).
* `budget` is an iteration/node count for tournaments (reproducible, hardware-independent) and wall-clock for interactive play.
* Agents may optionally return a **decision trace** (top-k candidates, scores, active plan, search stats) for logging.

### 3. AI component library

Components behind small interfaces, composed by config:

| Component | Variants to compare |
|---|---|
| Evaluator `(state) → score vector` | BSR heuristic, influence-map, drafting-weight tables, weighted features; always a vector per player |
| Battle oracle | exact Markov, Monte Carlo, cached table, conquest-chain DP |
| Search skeleton | greedy, minimax/expectimax, MCTS, BRS, OEP, portfolio search |
| Multiplayer backup policy | MaxN vector, Paranoid, BRS, scalarised (`own − max others`, rank) |
| Chance handling | enumerate, bucket(k), sample |
| Selection / prior | UCT, PUCT with heuristic prior, progressive widening |
| Rollout | none (eval cutoff at depth d), random, heuristic script |
| Action abstraction | raw micro-actions, scripted macros, theatre-level orders |
| Strategy layer | fixed, posture → risk parameter |
| Commitment | none, hysteresis penalty, persistent operation objects |
| Determinizer (later) | none, PIMC, ISMCTS |

Agents are declared as data, which is what makes ablation and tuning trivial:

```toml
[agent.mcts_paranoid]
search = "mcts"
backup = "paranoid"
chance = { kind = "bucket", k = 4 }
rollout = { kind = "cutoff", depth = 2 }
evaluator = { kind = "weighted", weights = "tuned_v3" }
iterations = 2000
```

A registry/factory builds agents from config; a config hash + git commit identifies an agent version in results.

### 4. Arena

* A **match** = (ruleset, map, seat→agent config, seed). Fully deterministic given these.
* **Separate RNG streams**: game dice vs each agent's internal RNG, so changing one agent's randomness doesn't change the dice others see. For duplicate games, derive battle dice from a per-battle key (e.g. seed + turn + battle index) to get closer to common random numbers.
* Schedulers: round robin, gauntlet (candidate vs fixed pool), duplicate (rotate seats over the same seed), SPRT head-to-head.
* Parallel across cores (one game per worker).
* Results store (SQLite to start, Parquet if large): one row per (game, seat) — agent id/config hash, map, ruleset, seat, placement, turns survived, final territories/production, decision time, nodes searched.
* **Behaviour metrics**, not just win rate, aimed at the known failure modes: plan churn / flip-flop count (target or destination reversed within N turns), forces committed vs used, idle units, average attack odds taken.
* Tuner (Optuna / CMA-ES) drives the arena as a black box over config parameters, evaluating across all maps.

### 5. Logging & visualisation

* **Game log** (JSONL): ruleset + map + seed + agent configs + action sequence. Exactly replayable, small. Default-on in tournaments.
* **Event log**: derived by replaying (battles, captures, eliminations) — no need to store.
* **Decision traces**: separate, optional stream; enabled for selected games/agents only.
* Consumers, all independent of the engine run:
  * replay viewer (web page: map as node-link graph or polygons, turn slider, decision trace side panel),
  * analysis notebooks (ratings over time, win rate by seat/map, game length distributions, behaviour metrics),
  * later a search tree inspector.
* Map files carry node coordinates (polygons optional), so a new map is viewable immediately via a graph layout.

### 6. Maps

* One map format: territories, adjacency (land / sea / strait), regions & bonuses, coordinates, later sea zones and production.
* Validator: symmetric adjacency, connected, every region non-empty.
* Procedural generator for training/tuning sets; hand-made maps (classic, UK counties, US states, Japanese provinces) held out as test sets.

### 7. Testing

* Rules unit tests and property tests (armies conserved, no illegal states).
* Perft-style legal action counts from fixed positions.
* Determinism: same match → identical log.
* Battle oracle equivalence: dice simulation vs Markov table, statistical test.
* Benchmarks: games/sec with random agents, playouts/sec, as regression checks.

---

# Language choice

Requirements: fast forward model and search (millions of state copies/playouts), comfortable scripting for experiments/tuning/analysis, and a path into a shipped game.

| Option | Exploration | Speed | Embed in a game |
|---|---|---|---|
| Pure Python (+ Numba) | Excellent | Poor for branchy tree search; Numba helps array code, not object-heavy search | Poor |
| JS / TypeScript | Good | Moderate | Web excellent; Godot no |
| C# | Good | Good | Godot (C#) yes; web via Blazor/WASM awkward; Python bindings awkward |
| C++ + pybind11 | Good via Python | Excellent | Godot GDExtension, web via Emscripten; slower to develop, easier to get memory bugs |
| **Rust + PyO3 (maturin)** | Good via Python | Excellent | Godot via `godot-rust` (gdext), web via WASM (`wasm-bindgen`), native binaries |
| Julia | Good | Excellent | Poor packaging into games |

**Recommendation: Rust core + Python orchestration.**

* **Rust**: engine, rules, battle oracles, evaluators, search skeletons, arena runner (rayon for parallelism). Arena-allocated trees (indices, not pointers) avoid borrow-checker pain in MCTS.
* **Python** (via PyO3 bindings): tournament configs, Optuna/CMA-ES tuning, pandas/notebook analysis, plotting. Python can also implement the `Agent` interface directly for quick prototypes — slow, but fine to test an idea before porting the winners to Rust.
* **Later**: the same Rust crate compiles to WASM for a web UI and to a GDExtension for Godot, so the original python/js/godot question becomes "which front end", not "which engine".
* Cost: Rust's learning curve and compile times. If that is a blocker, C++ + pybind11 is the like-for-like alternative.
* Avoid implementing the rules twice (e.g. Python prototype then Rust): Risk's rules are small enough to write in Rust from the start, and two implementations will drift.

---

# Roadmap

1. **Core**: Rust Risk rules + classic map + random agent; JSONL game log; Python bindings; determinism, property and perft tests; benchmark.
2. **Arena**: scheduler, parallel runner, SQLite results, TrueSkill ratings; port baseline agents from the old repo (passive, aggressive, pacifist, greedy BSR).
3. **Battle oracle + first search**: Markov oracle and conquest-chain DP; MCTS skeleton with pluggable backup / chance / rollout; first ablations (MaxN vs Paranoid vs BRS on identical MCTS).
4. **Maps & tuning**: map format, validator, the hand-made maps, procedural generator; Optuna tuning across maps; held-out map evaluation.
5. **Strategy & commitment**: influence maps, auto theatres, coordinator auctions, persistent operations, risk-parameter strategy layer; behaviour metrics for flip-flopping.
6. **Rule extensions**: naval/transport ruleset (draft: `docs/rules-naval.md`, where the commitment work gets tested properly), then the Napoleonic ruleset (draft: `docs/rules-napoleonic.md`: forage supply, marshals with army sheets and experience, battles with retreat and pursuit, multi-unit-type combat), then Shogun-style mechanics (sealed bids for turn order and ninja, castles, generals with large armies).
7. **Front end**: replay viewer first, then playable UI (web via WASM or Godot via gdext).

---

# Future variant: WEGO (simultaneous orders) (2026-11-28)

The user's idea, from an old computer Risk with a "same time" mode: every side plans its orders at the same time, then all are executed together. The aim is to remove the waiting between turns. Not planned yet; these are notes so current work stays compatible.

- **Engine:** a new turn structure. There's an orders phase (each seat submits placements, attacks and moves), then a resolver.
  - The resolver needs rules for: armies crossing the same border in opposite directions (a border clash); several attackers on one territory; moving into a territory that falls in the same phase; and the order in which battles resolve.
  - Mid-turn choices become standing orders written in advance: how many to move in after a conquest, Napoleonic retreat thresholds, which armies join.
  - The Napoleonic retreat policies are already this shape, and "orders to marshals" suits the theme.
- **Agents:** the hard part.
  - Greedy and Wolf adapt fairly easily: plan against a predicted opponent response.
  - MCTS assumes sequential turns, and simultaneous moves are a different kind of game. Options: decoupled UCT, sampling opponents' orders from greedy, or regret matching. This is research-level, but tractable for a prototype.
- **UI (Godot):** plan orders as arrows on the map, then watch an animated resolution. It suits Godot better than the web page did.
- **Network play:** WEGO fits it well, since nobody waits on anyone else. Hot seat still has humans planning one after another behind the cover, but no waiting on the AIs.
- **Keep compatible now:**
  - sessions prompt a given seat, not only "the current player" (already needed for defender joining and mercenary bids);
  - in-battle choices can be expressed as standing orders;
  - the UI doesn't assume that only one player acts at a time.

# Queued: Napoleonic rules for human players (2026-11-28)

Human play (crates/play + viewer/play.html) still rejects forage, marshals, battles and unit types. The UI that's missing:
- **Armies:** select and march (`march_army`), choose a skill after a victory (`level_up`), see army size, level and caps.
- **Battle panel:** dice and losses per round, odds, Press on / Retreat, and choosing which armies join (`join_battle`).
- **Unit types:** `raise` for cavalry and artillery; typed occupy and fortify (a count with the usual mix, plus optional per-type counters); show the mix (`8i 2c 2a`).
- **Forage:** show limits and preview attrition.
- **Odds:** use the typed odds in the odds tool.
- **Server:** allow the rules and prompt for the battle and join phases.
- **Rules help** on the page.

Queued in two parts:
1. Napoleonic play on any map, after the `difficulty` branch merges (it edits the same play files).
2. The Europe scenario: nation choice, trade zones, reform, and later ship groups, after Europe phase 1 (and phase 4 for ship groups).

**Superseded (2026-11-28):** the web play page is frozen; this UI will be built in the Godot prototype instead (`docs/godot-plan.md`, phase 2).

# Europe ruleset: decisions and playtest questions (2026-11-28)

The design draft is `docs/europe.md` (branch `europe`). These are the user's answers to its questions. Most are provisional until playtesting.

1. **Nations:** have both Spain and the Ottomans. That makes a 7-player game, with Spain and the Ottomans each available as a nation. Playtest the 6- and 7-nation games.
   - Cost of more seats for agents: greedy and wolf barely notice. MCTS does: a round becomes 7 player-turns, so the same iterations look less far ahead.
2. **Fewer humans:** no special rules. Agents fill every nation that has no human, so the scenario always plays at full strength. (Dropped nations becoming neutral, or merging into a neighbour, aren't needed.)
3. **Capitals count 1 VP,** like other cities. Losing a capital is already costly (income halved, no muster). Revisit only if testing shows capitals are ignored.
4. **No flat income bonuses.** Bonus income must be something another player can take. Britain's trade income comes from controlling key sea zones it starts with, e.g. the Channel, North Sea and Atlantic approaches. An enemy fleet contesting or holding the zone takes the income away or diverts it. The same applies to Spanish silver, e.g. an Atlantic zone. To define: what "control" means (only your fleets there? no enemy fleet?), how much each zone pays, and whether a captor gains it.
5. **Russia:** a small income penalty, to offset its safe edge-of-map position. It needs a way to lift the penalty mid- or late-game, to playtest. Candidates:
   - holding a warm-water port (the Black Sea, or Constantinople);
   - holding Warsaw or another western territory;
   - "reforms" after round N.
6. **Marshals can embark** with their army, otherwise Britain is stuck. Phase 4 of the draft (naval × Napoleonic) covers this: typed cargo, marshals at sea and typed landings.
   - **Ships as stacks.** In play, each ship moves individually, which is fiddly. Ships should move as a group with shared movement, with a way to join and split groups, like other counters.
   - This is mostly UI: a group move can be issued as several per-ship moves.
   - But it also touches the rules: the engine fights fleets one at a time as they enter a sea, so a group moving together should attack together (a combined fleet battle). Decide in phase 4.
7. **Neutral territories:** a reserved neutral owner in the engine is recommended over a passive extra seat. See the notes below.

**Neutral owner, explained.** Territories can be owned by a special "nobody" owner (e.g. id 255) instead of a player.
- Neutral territories hold a garrison and can be attacked like any territory.
- Neutral is not a seat. It has no turn, no cards, no income and no placement in the results.
- Conquering the last neutral territory eliminates nobody.
- Code that indexes per-player arrays by owner needs a guard, because a neutral owner isn't a player index. The places: stats, features, attitudes, viewer colours and the play page.
- The alternative, a passive seat that never moves, needs no engine work. But it adds a turn slot and an extra placement to every result. It also enters the duplicate seat rotation, the learned evaluation's softmax, attitudes and MCTS. Every per-seat statistic would need it filtered out.

**Update (2026-11-28, second round):**
- **One scenario only.** No 6-nation variant and no land-only variant: the Napoleonic Europe game is the 7-nation scenario on `europe-naval`.
- **Trade zones:** the Channel, North Sea, North Atlantic (Britain) and Iberian Atlantic (Spain), 1 each, to start. Add others later if needed: the Baltic, the Mediterranean.
- **Reform instead of a timed or territorial lift:** Russia starts with a small income penalty and can *spend* points to "reform" and remove it. The Ottomans get the same mechanic (historically Selim III's Nizam-i Cedid reforms), with their own penalty and cost. Both are tuned in playtesting.
- **Transport capacity 3** on Europe. Groups of ships fight as one side (combined fleet battles).
- **Minor powers instead of true neutrals** (replaces decision 7). The neutral territories (German states, Italian states, Scandinavia) are held by minor powers, **one seat per minor power** (e.g. Sweden, Denmark, Bavaria, Naples), each run by its own instance of a cheap agent, not MCTS.
  - The agent's weights are very different from the majors: hold and maintain its garrisons, and retake lost home territories.
  - **Small outside goals:** a minor may also have a modest goal, as scenario data (target territories, an aggression limit, a cap on expansion), e.g. Sweden taking Norway when weakly held. Goals are pursued only against weak garrisons, so minors don't snowball.
  - **To the majors, all minors count as one** non-scoring side: MCTS, the learned evaluation, attitudes, results scoring and seat rotation treat them together. MCTS models every minor with the fixed policy, without branching on them.
  - Results and statistics must mark minor seats, so they're excluded from scoring and per-seat comparisons.
  - Later: alliances and diplomacy with the minors.
- **Greedy:** after all branches are merged, make the compactness fix the default (`compact_weight=1`, `attack_threshold=0.7`) together with the big-stack fix. Then regenerate the golden logs, redo the difficulty calibration, and refit the learned evaluation. (Done on branch `retune`, 2026-11-28, except the refit; docs/notes.md.)

**Update (2026-11-28, third round, answers to the phase 1 measurements):** a strong Britain is historical, so add a distraction (the Americas) rather than weaken it; make battles more decisive (stronger marshals, dead marshals stay dead) and measure with victory cities; keep invasions of Britain; minors stay fragile until diplomacy; agents must value trade (greedy job, eval feature, maybe trade VP); reform costlier or risky. Capitals count 1 VP. Implemented as rule options in phase 3 (`docs/europe.md`, "Phase 3 decisions"; measurements and recommendations in `docs/notes.md`, "Europe 1805: phase 3").

**Update (2026-11-28, fourth round, answers to the phase 3 measurements):** the Americas are reverted for now (the idea stays: France should be able to distract Britain); risky reform at 90% in the preset, costs unchanged; dead marshals stay dead in the preset, battle dice off; named game lengths (short, middle, total domination) replace the single VP threshold; new: Britain's domestic unrest (pay or risk home territories revolting to a rebel seat). Implemented in round 4 (`docs/europe.md`, "Round 4 decisions"; measurements in `docs/notes.md`, "Europe 1805: round 4 (game lengths, unrest)").

**Phase 5 (queued): helping the powers in the middle (Austria, Prussia).** Option names are provisional.
1. **Reform after defeat** (historical: Prussia after Jena, under Scharnhorst and Gneisenau, with the Landwehr; Austria after 1805, under Archduke Charles).
   - Losing the capital, or a large defeat, unlocks a cheap reform that gives income and/or militia.
   - It is a catch-up mechanic that reuses the reform machinery.
2. **Historical starting relationships.**
   - A rule option, historical or ahistorical, that seeds the AIs' starting β from historical ties and recent history.
   - Examples: Austria and Prussia mildly friendly (shared German culture); the Third Coalition partners (Britain, Austria, Russia) friendly; Britain and France hostile; Spain friendly to France.
   - The β values then evolve under the normal attitude rules.
   - The scenario data holds the matrix, and a human-facing summary should show it.
3. **British subsidies.**
   - Britain may pay part of its income to another major, as historical British gold for the coalitions did.
   - It gives Britain's surplus a use and moves strength to the middle.
   - Agents subsidise allies they are friendly towards (high β) who are fighting the leader.
4. **Unrest and invasions (user, 2026-11-28):**
   - Britain's unrest rises by 2, not 1, whenever Britain does not hold all of its home territories (stacking with the income-leader +2? decide: take the max, or add them, and measure).
   - Proposed link: a French army ashore in Britain or Ireland raises unrest further, echoing the French-backed Irish rising of 1798.
   - Put unrest in the preset (recommended).
   - Marshals keep order where they stand; keep this unless it proves too strong, in which case a marshal halves the revolt chance instead.
   - Lower greedy's `trade_weight` from 2 to 1 (more invasions, Britain's score unchanged in round 4), together with the `retune` branch.
5. **Spain is ahistorically strong (.72–.78).**
   - Likely an edge-of-map effect: one easy land front (the Pyrenees), Portugal and Morocco to grow into, and France busy in the east. First, diagnose from logs where Spain's gains come from and who attacks it.
   - Historically Spain was a bankrupt Bourbon state, France's ally in 1805, and taken over from the inside in 1808 (Bayonne), but its guerrilla war tied down 200–300,000 French troops: easy to conquer, ruinous to hold.
   - Mechanics, measured in this order:
     - (a) Spain starts friendly to France, via the historical relationships (item 2).
     - (b) A "Bourbon decay" income penalty with a reform, like Russia and the Ottomans.
     - (c) **Guerrilla resistance:** occupied Spanish home provinces pay the occupier little or nothing (mostly given by home-province income), wear down light garrisons each turn or spawn partisans (a rebel seat, like the Radicals), possibly even after Spain is eliminated.
   - Build resistance as a general per-nation scenario setting (later reusable for Russia's 1812 partisans or the Tyrol), on for Spain only at first.
6. **User decisions (2026-11-28, on items 4–5):**
   - Lower greedy's `trade_weight` to 1: yes.
   - Every edge-of-map nation gets a special penalty rule: Britain (unrest), Russia and the Ottomans (reform), Spain (Bourbon decay with reform).
   - **A generic uprising system replaces the Britain-only unrest.** Each nation can have an unrest/resistance track, and each territory a **resistance score** (scenario data) that sets how readily it revolts against an occupier, or against its own owner when unrest is high. Britain's domestic unrest and Spain's guerrillas are both cases of it; rebels go to a rebel seat (the minor machinery).
   - **Balance by pairs:** for each nerf to an edge nation (Britain, Spain, Russia, Ottomans), add a buff for the middle (Austria, Prussia): reform after defeat, historical relationships, British subsidies, then fortresses or interior lines if needed. Measure after each pair, and stop when the per-nation scores approach evens (target 0.35–0.65, ideally closer to 0.5). Measure on top of the phase 5 economy (no region bonuses, home-province income, city-only recruiting), because the economy changes shift balance a lot.
7. **Uprisings: two kinds, one model (user, 2026-11-28).**
   - Loyalist resistance against an occupier wants the old nation back: Spain's guerrillas, the Tyrol in 1809, Calabria in 1806, Russian partisans in 1812. A revolt against one's own government may side with an invader: British radicals, Ireland in 1798 with Humbert's French landing at Killala.
   - **Model:** each territory has a resistance score and a **sympathy** nation (scenario data); for most territories the sympathy nation is the home nation.
     - An uprising happens when someone other than the sympathy nation holds the territory and resistance or unrest is high enough. It is more likely when the sympathy nation is adjacent or has just landed nearby.
     - **When the sympathy nation walks in, the rebels do not fight.** The territory passes to that nation, and a fraction of the partisans (default 1/2, tunable; 1/4 is the cautious alternative) joins its army; the rest disband.
   - **Britain under this model:**
     - Ireland, with sympathy for France: rebels join a French landing.
     - English radicals: driven by the unrest track; their seat may count as friendly to France.
   - First cases: Spain (guerrillas), Ireland (France), the Tyrol (Austria, against Bavaria and France; this helps the middle), Serbia (Russia, against the Ottomans).
   - Poland (sympathy for France, against Prussia) is historical (1806) but hurts the middle. Leave it for later, or tie it to a Duchy of Warsaw minor that France can create.
   - Other precedents: the Batavian (1795) and Parthenopean (1799) uprisings that welcomed the French, and the Orlov revolt (1770).
- **Status (2026-11-28, branch `nations`):** items 1–3, 5 and 7 are built as `nations.*` options (off in the preset) on top of the round 5a economy, with agent support, logs, viewer and tests (`docs/europe.md`, "Nations (phase 5b)"). Sanity runs with 7 × greedy: reform after defeat and historical relations help Austria and Prussia; subsidies mostly help Russia (the "leader" is the income leader, usually an edge power). Next: balance pairs (`docs/notes.md`, "Nations (phase 5b)").
- If the middle still collapses: fortress cities and mountain borders as defence bonuses (Magdeburg, Olmütz, Mainz, the Quadrilateral, Bohemia, the Alps), then interior lines (longer moves inside home territory).
- Not adopted: better troop quality (unhistorical: Prussia's army in 1806 was outdated) and levée en masse (too static).

**Cards (user, 2026-11-28, leaning towards):** remove the Risk card system from the Europe game: it is too gamey and swingy for a Shogun / Axis & Allies style. Possibly keep a toned-down bonus as **random events** instead (for example a good harvest, a mutiny, a windfall, bad weather), small and readable rather than a growing card hand. To do:
- a `cards: off` rule option (the engine has no such option yet: `CardBonus` is only Escalating or Fixed);
- measure Europe without cards (game length, balance);
- design events as a separate small system.

**Phase 5b results (merged into master 2026-11-28).** Sanity runs: 7 × greedy, 150 games each, with the preset. Mean place score; 0.5 = even.

| run | Fra | Bri | Aus | Pru | Rus | Spa | Ott |
|---|---|---|---|---|---|---|---|
| preset | .35 | .72 | .09 | .24 | .55 | .75 | .80 |
| uprisings | .32 | .69 | .09 | .28 | .51 | .78 | .82 |
| Spain's decay | .35 | .74 | .10 | .27 | .55 | .73 | .77 |
| reform after defeat | .30 | .72 | .14 | .31 | .48 | .75 | .80 |
| subsidies | .35 | .60 | .10 | .21 | .71 | .78 | .75 |
| all five | .29 | .58 | .24 | .17 | .79 | .77 | .67 |
| attitudes, historical relations | .25 | .74 | .17 | .25 | .57 | .74 | .78 |

- **Every mechanic fires:**
  - about 5 risings a game, 3 of them successful;
  - Spain liberates about 1.2 territories a game;
  - Austria and Prussia make the reform after defeat in almost every game;
  - Spain always makes its decay reform;
  - Britain pays about 80 subsidy points a game, and spends about 23 on unrest with only rare revolts.
- **Effect on balance:** reform after defeat helps both middle powers. Historical relations help Austria, but only for AIs with a personality, since they act through attitudes. Subsidies mostly feed Russia. With all five on, Austria reaches .24 but Prussia falls to .17, while Spain (.77) and Russia (.79) stay high.
- **Left undone:**
  - Garrisoning against uprisings is a one-unit placement, which city-only recruiting usually forbids.
  - The aggressive, passive and random agents ignore the mechanics.
  - Pre-5b sample logs (16 seats) replay from their events but can no longer be re-simulated from their seed (the scenario now has 20 seats).
- **Open questions for the balance round:**
  1. Should the subsidy "leader" be measured by VP or placement score rather than income? Income usually points at an edge power, so the money goes to Russia.
  2. Should balance runs give greedy personalities, so historical relations take effect?
  3. Should garrisoning against uprisings use fortify moves, given city-only recruiting?
  4. Guerrillas in Spain hit Britain hardest: it lands there and loses about 0.9 provinces a game. Is that intended?

**Seasons (user, 2026-11-29; queued after phase 4).**
- **Scale:** a round is one season. Spring, summer and autumn are campaigning rounds; winter is every 4th round. 30 rounds is about 7.5 years (1805–1812); consider 40 rounds to reach 1815. This replaces the docs' half-year rounds.
  - *Why:* in 1812 Napoleon covered roughly 8–10 of our territories in about 3 months, which is a few turns at 1–2 territories a turn.
- **Winter by territory:** a per-territory (or per-region) winter factor applied to forage limits.
  - Harsher in Scandinavia and the east (Russia, Poland, the Baltic).
  - Milder in the oceanic west (Britain, the Low Countries, western France) and the south (Iberia, Italy, the Ottoman Mediterranean).
  - Builds on the existing `forage.winter_every` / `winter_factor`; scenario data holds the factors.
- **Unpredictability:** a small chance each winter to be extra harsh (a lower factor), and/or a late spring where winter effects drag on into the next round. Use the game RNG and log it as events ("a harsh winter", "a late spring"), so it stays deterministic.
- **On screen, Total War style:** the season and year ("Spring 1806") in the Godot UI and the web viewer, a winter overlay or tint, and the weather events in the action log.
- **Agents:** forage limits already constrain them. Check that greedy, wolf and MCTS avoid wintering big stacks in harsh territories; MCTS sees the season through the state.
- **Measure:** game length, attrition losses, and how often big eastern campaigns fail in winter (the 1812 test).

**After round 5a (user, 2026-11-28):**
- **Border gore:** set aside; it is a side effect of expansion. City recruiting stays an option, off.
- **Greedy:** no further tuning for its own sake. It matters as MCTS's rollout and prior policy, and as the cheap reference agent. Fix it only where it plays new rules badly (e.g. city recruiting, logistics).
- **Austria:** wait for phase 5b's mechanics, then the balance pairs.
- **Switzerland:** falling to France is historical. Still add a mountain/fortress defence bonus, so taking it is a trade-off rather than an obvious move. Do this in the balance round.
- **Province values:** almost nowhere in Europe should be worth 0. Scale values up: ordinary provinces at least 1, rich ones and capitals proportionally more, with unit costs and other income terms scaled to match, so totals stay comparable. Do this in the balance round, after 5b merges.
- **Difficulty is frozen until real human playtests:**
  - The user is happy with Easy and Normal, mercy stacking across MCTS seats, Hard and Expert being brutal ("they get what's described"), and the fearful quirk (few agents will get that personality).
  - No more calibration until the rest of the rules are in and there are playtests.
  - The learned evaluation refit also waits until the rules settle, since its features depend on the rules.

**Economy and recruitment (user, 2026-11-28; queued for phase 5):**
- **Drop the region bonuses in the Europe game.** `europe-naval` still has Risk-style bonuses (France 6, Rhine 5, Prussia and Poland 5, Italy 5, ...) on top of territories ÷ 3. Make them a rule option: off in the preset, bonuses kept on the map file for the classic rules.
  - Consider income per territory, as Axis & Allies' IPC values do: cities and rich provinces worth more, set in the scenario data. Victory cities and trade already carry part of this.
- **Recruit only in cities.** New units can only be placed in cities (victory cities and other named towns, set in the scenario data).
- **Units bought outside the starting home territory cost double.** "Home" is the nation's starting territories in the scenario.
  - Aims: reward logistics (march armies from home), slow the snowballing from conquests, and reduce the border gore (no instant garrisons on every new border).
- **Knock-on work:**
  - placement legality in the engine;
  - the agents' placement (greedy, wolf, hahn, minor and MCTS move generation: placements limited to cities, with cost);
  - the play server and Godot UI showing where recruiting is allowed and at what cost;
  - minors already don't place, so they are unaffected;
  - measure balance, game length and border shape (`tools/europe_stats.py`).
- **Home-province income for every nation (user, 2026-11-28).**
  - Each home province pays its original owner a small extra income, on top of the province's base value. A conqueror collects only the base value.
  - Losing home hurts the defender more than it helps the attacker. This damps snowballing, makes reconquest worth it, and makes deep conquests less lucrative.
  - It is the same "home" as the double-cost recruiting rule, so the two reinforce each other.
  - Applies to majors and minors alike. For minors it is the income floor below.
  - Size it so that a nation that has lost no provinces earns about what it does today, once the region bonuses are gone.
- **Minor powers need a real chance to turtle and recover (user, 2026-11-28).**
  - Today a minor's income is home territories held ÷ 2, rounded up. Every minor has 1–2 home territories, so each gets 1 army a turn, and about 90% are knocked out by the end of a game.
  - Options, all rule options, measured by minor survival and by whether the majors' balance shifts:
    - **More income:** through the home-province bonus above; if that is still too little, a base of 2–3 per turn, or a capital worth more.
    - **A defensive bonus in the capital:** fortress dice or a defensive advantage, which fits the city and fortress idea above.
    - **Militia:** when a minor's capital is attacked, it raises a levy.
  - The minor agent gets a **turtle mode:** it stacks on its capital and fortifies within home; it currently never fortifies.
  - Minors recruit in their capital at the home price, so city-only recruiting does not hurt them.
  - Later: annexation penalties and diplomacy with the minors (already planned).
- Engine follow-ups for the replay (from Godot M2): log the unit types when armies board a ship, and marshal army sizes when they change, so replays stay exact.

**Round 5a (2026-11-28, built):** every item above is a rule option (`docs/europe.md`, "Economy (round 5a)"; measurements in `docs/notes.md`, "Europe 1805: round 5a (economy)"). In the preset now: no region bonuses, province income with the home bonus, no cards, minor turtle with fortress capitals (+3). City-only recruiting (double cost away) stays off pending a decision: it needs the middle length at 7 VP. Greedy `trade_weight` is 1. Replay events `loaded.units` and `army_size` are in.

Difficulty calibration and the learned evaluation assume cards, so redo both for Europe once this lands. The standard Risk-style maps keep fixed cards until mercenaries or events replace them.

**Phase 4 and the treasury (2026-11-29, branch `europe`):** naval play under the Napoleonic rules is built (typed cargo, marshals embark, ship groups, landings as army battles, garrison cap on unload; greedy plans marshal landings), and the treasury is on in the preset. Invasions of Britain: attempted in about 25 of 100 games, successful in 12–16; Britain's score unchanged (.72 with 7 greedy), France up (.35 → .58). Details in `docs/notes.md`, "Europe 1805: phase 4".
- **Merged into master (2026-11-29).** The merged master passes the workspace tests with overflow checks.
- **Open questions from phase 4:**
  - Allow escorted embarkation from a contested sea (the Channel)?
  - MCTS doesn't join ship groups, so its armies sail without escort; about 0.6 marshals a game are lost at sea.
  - wolf and hahn don't use ships.
  - The learned evaluation doesn't value the treasury.
  - Make Russia's and the Ottomans' reforms cost more than a turn's income, so saving for them is a real choice?
- **Balance after phase 4:** the problem is France and the Ottomans high, Austria and Prussia low, rather than invasions of Britain.

**Balance round (2026-12-01, branch `balance`):** Austria and Prussia are fixed by pairs of nerfs and buffs (`docs/notes.md`, "Europe 1805: balance round"; options in `docs/europe.md`, "Balance round"). New rule options, all on in the preset: fortresses (walls on the Austrian, Prussian and French fortress lines, and the Alps for Switzerland), scaled province income (every province pays: 5 points a unit, capitals 10, towns 2, others 1), and treaties (Austria–Russia, Austria–Prussia, Prussia–Russia, France–Prussia for 6 rounds; Austria–Ottomans, France–Spain for 4). Every phase 5b option is now in the preset too (uprisings with Balkan resistance for Russia, Spain's decay 3 for 15 and the Ottomans' 2 for 10, reform after defeat, historical relations, subsidies aimed at the VP leader). Mean place scores with 7 greedy: France .40, Britain .51, Austria .54, Prussia .58, Russia .52, Spain .52, Ottomans .43 (all in 0.35–0.65; before .57/.72/.09/.20/.47/.63/.81); mixed field .56/.48/.49/.55/.59/.50/.33. Costs: longer games (a third to almost half reach round 30) and fewer minors surviving. Open: Spain's decay is effectively permanent; treaties carry much of the balance (breakable for humans?); game length; Switzerland still falls.

**Diplomacy round (user, 2026-12-01; next engine round after the balance merge).**
- **Subsidies become a general rule:** any major may pay any other major, with no minimum or maximum (up to its pool). The agents' rule must change with it: today's heuristic would make every non-leader AI pay a quarter of its income. New agent rule: pay only when it helps the agent's own plan (e.g. a power fighting the leader on a front the payer cares about), or to win acceptance of a deal.
- **Britain's nerf stays a nerf:** no reward for paying. Instead, Britain's unrest rises when it does nothing against France (the VP leader), e.g. no subsidy paid, no attack on France or its allies, no British troops on the continent that round.
- **Treaties are breakable:** breaking one early costs unrest for the breaker and lowers every other major's friendliness (β) towards it. The starting treaties stay, with their turn counts.
- **A diplomacy screen** (Godot, after the `godot` branch merges) with offers between majors:
  - **payment** (a one-off subsidy, or a sweetener attached to another offer);
  - **non-aggression treaty:** a turn count and a cost for breaking it early, like the starting treaties;
  - **military access:** armies may move through the other's territory without annexing it (non-annexing moves), so marshals can march through friendly land;
  - **trade treaty:** +2 income each while it lasts.
- **The agents accept or reject** an offer when it improves their plan's score and their friendliness towards the proposer is high enough, or when they are desperate enough (losing badly or facing the leader). They also make offers of their own.
- **Moves through friendly territory:** besides annexing moves (conquest), a non-annexing march through a nation with military access (or an ally).
- **To settle in the design:** how a human answers an AI's offer made during the AI's turn (the same engine gap as the defender prompt); keeping it WEGO and network friendly (offers as actions in the log).

**Diplomacy round built (2026-12-02, branch `diplomacy`, merged 2026-12-02):** options `nations.subsidies_general`, `passive_unrest` (Britain's unrest +1 for a turn that leaves a leading France alone), `breakable` (`break_treaty`: unrest +3, friendliness −0.15 with everyone; quiet unrest tracks for every major), `diplomacy` (offers of peace, access and trade with a payment sweetener; `march_through` for access). An offer puts the game in phase `respond` with the responder as the acting seat (`GameState::actor()`), answered at once even in hot seat; the `play` prompt names the responder (`diplomacy.respond`) for the Godot hand-over screen, and the same mechanism can serve the defender prompt. All four are in the preset, trade off (`trade_income` 0: trade stalled games and sank the Ottomans). The diplomacy screen itself waits for the `godot` merge. Details: `docs/europe.md`, "Diplomacy"; measurements: `docs/notes.md`, "Europe 1805: diplomacy round".

**After the diplomacy round (user, 2026-12-02):**
1. **Long games:** test with longer limits to see whether games finish. Is it a stalemate, or are the AIs struggling (especially at sea)? A low win count is unwelcome.
2. **Offers that may be refused:** AIs may make them to other AIs, never to humans. Crazy terms offered to the player are a bad strategy-game trope.
3. **Trade treaties stay off.**
4. **Armies may stop in access territory,** which can help defend it. A guest army near or above the province's supply level raises the guest's unrest. Above the supply level it also lowers the host's friendliness, unless the province is under threat.
5. **Merge every branch into master,** then build the Godot diplomacy screen.
(Branch `diplomacy2` covers 1, 2 and 4; branch `godot` covers 5.)

**Second diplomacy round (2026-12-03, branch `diplomacy2`, merged 2026-12-03):** the long games are not stalemates: conquest runs steadily at ~8.5 territories a round, but peace offers keep ~30% of major borders quiet and 9 VP takes ~33 rounds (greedy) or ~39 (mixed, where MCTS idles). Agent fixes (treaty-aware threats and targets, MCTS naval moves filtered by greedy) bring greedy games from 52% to 44% at the round limit and lift the Ottomans to ~.45; the mixed field stays at ~80% (MCTS idles more without its wasted transports). Proposed, not adopted: `victory_vp` 8 (34% / 52% at the limit) or a longer limit with seasons. AIs may now make modest offers to other AIs that can be refused, never to human seats (`Agent::is_human`, `ActContext::humans`). Standing access (`nations.access_stay`, in the preset: overstay unrest 1, friendliness −0.05 over the forage limit when unthreatened; expelled to the nearest own land when access ends). Details: `docs/europe.md`, "Standing access, offer risk, long games"; measurements: `docs/notes.md`, "Europe 1805: long games, offer risk, standing access".

**After the second diplomacy round (user, 2026-12-05):**
- **Counter offers** (one counter per offer).
- **Guest overstay:** the unrest goes to the host, not the guest.
- **When access ends,** the guest chooses: leave, or stay regardless as an aggressive act (Napoleon in Spain, 1808).
- **Marshals:** a dead marshal returns 2 turns later as a new rookie with no levels, replacing "dead stay dead". Britain gets a 3rd marshal. Level-ups take effect after the turn and are slower.
- **Game length:** seasons with 40–45 rounds, preferred to 8 VP.
- **To study:** why conquest is slow. The candidates are the anti-snowball rules, the defensive advantages, even skill in the all-greedy field, and MCTS idling late in the game.
- **To consider:** capitulation and peace terms instead of eliminating a major outright (a Risk-ism).
(Branch `rules3` covers the first four.)

**Muster rosters instead of the away-from-home cost (user idea, 2026-12-05; design with seasons):**
- Each province slowly restocks a roster of troops available to raise. Marshals move around to raise troops where provinces haven't recently been exhausted.
- Only rich provinces and cities can supply artillery.
- A change of owner or a lack of supply slows or stops restocking. Unrest lowers the province's effective muster limit.
- This would replace the double cost of recruiting away from home (`away_cost`, off today). It fits seasons, since winter and supply could slow restocking.
- To decide: whether to raise only where a marshal or city is, roster sizes from province points, the restock rate, and how the agents pick muster sites.

**AI to check (playtest 3):** Masséna sat on Sardinia (a dead end next to Provence) all game. Is this MCTS idling late in the game (known), or does some evaluation value a safe last marshal? This joins the late-game MCTS idling job.

**Next round decisions (user, 2026-12-05):**
- **Inactive marshals: AI scoring, not a rule (corrected 2026-12-05).** There is no rules penalty for an idle marshal. The agents' heuristic scoring should prefer active marshals (moving, fighting, reinforcing), because that makes better games. This belongs to the late-game MCTS idling job: an activity term in greedy's scoring and MCTS's rollout and prior policy, kept small so it never forces bad attacks. A "bored marshal rebels" random event goes on the random events list.
- **Map:**
  - generalise the Europe province borders (topology-preserving simplification, e.g. Visvalingam or Douglas-Peucker on shared arcs);
  - precompute sea zone polygons with a cleanup that keeps narrow straits clean and shortens sea borders (the Danish straits, Gibraltar);
  - rename the "X and Y" provinces.
- **Localisation file:** move user-facing strings (province, nation and marshal names, UI text, log sentences) to a localisation file keyed by id, so the user can clean up the names.
- **Godot UI:**
  - show and hide the log;
  - a simple/full toggle on the score table, the simple one compact;
  - a footer bar with each marshal and army's stats, where clicking focuses and zooms the map on it;
  - top-menu icons, with shortcut keys in tooltips;
  - the treasury always visible.
- **Tag, then specialise:** tag the generic state once the current branches merge (`generic-engine-v1` on master). After that, strip the non-Napoleonic rule variants and maps from the Godot game. The engine and arena keep them, and the tag is the way back for generic scenario testing or another setting.

**Battle rules round (2026-12-05, branch `battles`, merged):** battles in the preset are not defender-favoured (marching attackers win ~85% with 7 greedy); long games come from diplomacy and the VP bar. **Garrison battles** (`battles.garrison`, now in the preset): a garrison attack is an army battle (joiners, press on / retreat, the garrison occupies when it wins, no second attack after a failure); with greedy judging them by the typed estimate (`greedy:garrison_odds`, default) games at the round limit fall from 44% to 32% (7 greedy) and from 81% to 57% (mixed), all nations within .35–.65 except Britain .347. Options measured, not adopted: infantry attack 2 (`units.infantry_attack`; shorter games but the Ottomans collapse with 7 greedy; with garrison battles the most even mixed field, a playtest candidate), the marshal die (`units.marshal_die`; same Ottoman problem), one naval unit type (`naval.squadrons`, capacity 3; Britain holds the Channel twice as often and is invaded less, recommended for the next naval playtest). Details: `docs/europe.md`, "Battle rules"; measurements: `docs/notes.md`, "Europe 1805: battle rules".

**Rules round 3 (2026-12-05, branch `rules3`, not merged):** every item is a rule option, all in the preset. Counter offers (`nations.counter_offers`: one counter per offer, the proposer then accepts or rejects; AIs counter with the least payment or shortest term that makes the deal acceptable, and to human seats only with terms worth something to them); overstay unrest goes to the host (`nations.overstay_host_unrest`; the host keeps its friendliness penalty); when access ends a guest leaves or **stays regardless** (`nations.access_end_choice`: a breach plus an immediate typed battle to the end for the province it stands in, so no hostile armies share a province); a killed marshal returns 2 turns later as a named rookie (`marshals.rookies`, per-nation name lists; replaces `dead_stay_dead` in the preset); levels take 2 wins and apply after the turn (`marshals.level_wins`, `level_after_turn`); Britain's third marshal Stuart in Southern England with an army of 3 (+2 units). Greedy games run ~1.5 rounds longer (44% → 56% at the round limit, mostly from the slower levels); the mixed field goes from 81% to 90%. Every nation's mean placement stays within .35–.61 (Britain .40 greedy, .35 mixed). MCTS loses .05–.07 under the slower levels (its learned evaluation predates them). The AIs never stay regardless (the bar is high: p ≥ .85 for a province worth twice the breach, and guest armies are small when access ends, median 3 units). Details: `docs/europe.md`, "Rules round 3"; measurements: `docs/notes.md`, "Europe 1805: rules round 3".

**Preset round 4 (2026-12-05, branch `preset4`, not merged):** user decisions applied to the preset: infantry attacks at 2 (`units.infantry_attack` 2, `supported_attack` 2, so no artillery bonus: the battle round measured none, and 3 swung France by −.14 with 7 greedy), the marshal die on (`units.marshal_die`: attacker 3, defender 2), and no Ottoman reform penalty (scenario data; Russia's reform and the Ottomans' Janissary decay stay). Against main (garrison battles + rules round 3, which together reach the round limit in 60% / 83% of games) the round limit falls to 45% (7 greedy) and 57% (mixed), the leader's VP at round 30 rises 5.87 → 6.11 and 5.47 → 6.18, and every nation's mean placement is within .37–.62 (greedy) and .42–.57 (mixed). Without the Ottoman change the Ottomans fall to .34 with 7 greedy; with it they are .46/.51, so the Janissary decay is kept. **Difficulty labels** per major in the scenario data (`difficulty`, `blurb`; in the play API's map list and session seats and in the Godot new-game options as `nation_info`): Prussia and Austria Easy, France, Russia and the Ottomans Normal, Spain Hard, Britain Very hard (it never wins outright: France and Britain were expected easy, but France rarely wins outright and Britain can't reach 9 cities). **Long games** (round limit 100): every game is decided by round 100; with 9 VP the winner appears at median round 29 (greedy) / 36 (mixed), 14% / 24% still undecided at 45 and 1% / 10% at 60; with 8 VP medians 24 / 27, 8% / 14% undecided at 45. So a 45-round game with 9 VP would end by sudden death in 86% (greedy) / 76% (mixed) of games. Details: `docs/europe.md`, "Preset round 4"; measurements: `docs/notes.md`, "Europe 1805: preset round 4".

**Godot playtest 1 (user, 2026-11-29):** the notes are in `godot-play-test.md`. Quick wins (UI only) are on branch `godot`. Rules changes held back for one design pass, closer to Shogun than Risk:
- undo for purchases and movement until the first attack;
- moving units between garrison and army;
- garrisons moving 1;
- one combined move-and-attack phase instead of a separate end-of-turn move;
- provinces allowed to drop to 0 troops.
- From playtest 2 (2026-12-01):
  - marshal level-ups take effect after the turn, so a marshal can't snowball extra movement (done: rules round 3);
  - level-ups are slower: more points per ability step (in Shogun it took about 3 level-ups before a general moved 2) (done: 2 wins a level, rules round 3);
  - garrison battles play like marshal battles: rounds with Continue/Retreat, instead of the classic 1–3 dice and blitz.

**To playtest:**
- per-nation balance (target 0.35–0.65 mean placement);
- the game lengths (short, middle, total domination) and the 30-round limit;
- domestic unrest: does paying feel like a real choice for Britain;
- how often Britain is invaded (target: possible but rare);
- the sea-zone trade income;
- Russia's penalty and how it's lifted;
- group ship movement.

# Paused work (2026-11-27)

Paused by the user to make room for attitudes and difficulty (branch `attitudes`). Each branch has a `WIP` commit with the unfinished code; to resume, check out the worktree, `git merge master`, and pick up the tasks below.

**Napoleonic step 4: unit types** (branch `napoleonic`, worktree `../strategy-game-napoleonic`)
- Done, not merged: joining by choice (`97f2d0d`); step 4 design (`28f88c8`); **unit types wired in end to end (2026-11-27)**: `rules.units` (cavalry cost a parameter), Shogun-style typed combat in battles, blitzes and skirmishes, `raise` (cavalry and artillery fill army rows first), rows of 6, typed garrisons, `occupy_units` / `fortify_units` (any mix; agents and `legal_actions` use a few candidate mixes), attrition infantry first; greedy raises guns and horse by simulated value (`greedy:raise=false` for infantry only), typed odds for its attacks, joins and retreats; others infantry only; log fields (`docs/log-format.md`), typed replay and three features in `arena features`, viewer badge `⚔12: 8i 2c 2a`. Results in `docs/notes.md` ("Step 4: unit types").
- Findings: greedy buys artillery (8-11% of points), almost no cavalry (about 1%), at both cavalry costs; cost 3 halves the little cavalry bought and makes no score difference. Types help greedy (+0.14 escalating, +0.04 fixed in the mixed field; +0.15 / +0.13 against infantry-only greedy).
- **Balance pass (2026-11-27):** artillery costs 3 (cavalry 2); pursuit is 2 dice at 3 per cavalry (`pursuit_dice`, `pursuit_value`); a cavalry screen for retreats exists as a parameter (`cavalry_screen`, off); greedy's raise comparison counts pursuit and the screen (`greedy:raise_retreat`); hahn, wolf and aggressive use the typed estimate. Greedy now fields about 67% infantry, 25% cavalry, 8% artillery (escalating; 67/30/3 with fixed cards); raising beats infantry-only greedy .552 with escalating cards, even (.499) with fixed. Mixed field: greedy .597 escalating, .438 fixed (wolf .623). Results in `docs/notes.md` ("Unit types: balance").
- Open: greedy is weak with fixed cards against typed-odds opponents (its army and attack choices, not its raising); artillery is little used with fixed cards (3%); hahn, wolf and aggressive still raise infantry only (a rough raising rule for them would show what types are worth to other styles). The play page (per-type counters) is not done. Elites (row 3, committed reserve) after this.
- Also open from step 3: retreat-aware odds help with escalating cards (.537) but hurt with fixed (.479); kept off. Needs a bigger run or a per-card-rule default.

**Naval follow-up waves** (branch `naval-heuristics`, worktree `../strategy-game-naval2`)
- Done, not merged: multi-turn invasion plans (`c5afb4d`, `greedy:invasions`, default on). Archipelago: islands taken 95 vs 19, beats Wolf .81 and Hahn .43, but every game still hits the turn limit and it loses head-to-head to old greedy (.39) on the turn-limit tie-break (draw score level).
- Done, not merged: follow-up waves (`greedy:inv_waves`, default off; `inv_safety` 1.0). The WIP phase never ran because it ended whenever enemy fleets sat in the landing sea; now placements go straight to the beachhead and only the ferrying waits. Neutral on score on both maps (on vs off 0.499 / 0.501); 10–20% more islands held on the archipelago; still 100% turn limit there. See `docs/rules-naval.md`, "Follow-up waves".
- Rule experiments (archipelago, waves vs old): bigger transports (6–10) alone: 0% decisive. Upkeep (income − armies/10) + fixed cards + transports of 6: 16% decisive (26/160, all won by the invader). Upkeep was an env-var hack, reverted.
- Done (2026-11-27, after the user's go-ahead): upkeep rule option (`upkeep`, off); transports cost 1 (new naval default); beachhead hold option `inv_hold_all` (off: holds keep 70% of beachheads instead of 57% but plans land less, so no gain); `tools/island_stats.py` (beachheads kept, overseas territories); four asymmetric maps from `tools/mapbuild/naval_maps.py` (`mainland-islands`, `world-naval`, `inland-sea`, `europe-naval`) with a viewer test. Measured: see `docs/rules-naval.md`. Waves are neutral everywhere; plans pay on world-naval and mainland-islands; greedy loses to hahn on Europe (also without seas).
- Open: setups for the asymmetric maps (`deal_regions` or fixed starts, A&A-style unequal economies, instead of random deals); greedy's land play on Europe vs hahn; whether to make upkeep + bigger transports an archipelago preset.

**Human play on naval maps** (branch `human-naval`, worktree `../strategy-game-human-naval`): finished (`d6e987d`), not merged. Open questions: one marker per ship (suggested yes); moves left in the log (suggested not yet).

# Status and next steps (2026-11-24)

Detailed results are in `docs/notes.md`.

**Done:**
- Rust engine (Risk rules, fixed and escalating cards, map format, generator, exact battle odds), arena (parallel duplicate tournaments with resume, JSONL logs), replay viewer, and 7 maps.
- Agents: random, passive, aggressive, greedy, and MCTS (PUCT with greedy priors and rollouts, card-holding options).
- The learned evaluation (`eval=learned`): a feature dump from logs (`arena features`) and a conditional-logit fit (`tools/fit_eval.py`). With no rollouts it beats greedy, and P with it beats P.
- Naval ruleset engine v0 and greedy naval heuristics with per-ship commitments (merged into master). It builds, loads and lands, but only ties `naval=false` on twin-seas-naval.
- External baselines: `hahn` (port of Hahn 2010; his main findings reproduce) and `wolf` (reconstruction of Wolf 2005). Wolf beats greedy, aggressive and Hahn; P with the learned evaluation beats both baselines (0.63), but without rollouts loses to Wolf.
- Rule drafts: `docs/rules-naval.md`, `docs/rules-napoleonic.md`.

**Next, evaluation and search** (the current focus):
1. **Population refit:** play MCTS with `eval=learned`, log, refit on those games, and repeat (fitted value iteration). The search wants its own population's weights (L4, E2).
2. **TD targets** in place of final outcomes (less dice noise), from the same logs.
3. **Confirm iteration scaling** at the default rollout length (2,000 vs 500 head-to-head), and check escalating cards and the real-geography maps (E1, E3).
4. **Reach the next round:** macro-actions (a whole placement or attack plan as one tree move), tree reuse within a turn, and a transposition table (Zobrist hash).
5. **Evaluation v2 follow-ups:** done so far: Wolf's features, soft targets for turn-limit games, Hahn and Wolf games in the data; no-rollout MCTS now beats Wolf (0.520) and greedy (0.588). Long runs: P+v2 ties P+v1 at the default rollout length (the rollouts dominate), and **2,000 iterations now beat 500 (0.595)**. Next: make the evaluation good enough to shorten rollouts (TD targets, the population refit), since that's where the evaluation still pays. Score with the `draw` / `decisive` columns, not adjudication, whenever games hit the turn limit. More external opponents later: Lux SDK bots, Yura Domination's AIs (GPL, so port the ideas only).
6. **Tuning and ratings:** SPRT for head-to-heads, TrueSkill / Plackett–Luce, CMA-ES or Optuna on greedy and evaluation weights across generated maps, with held-out maps. Python bindings if the analysis layer grows.
7. **Opponent dynamics:** a history-aware "retaliator" agent, then leader-gap and pairwise-threat features in the evaluation.

**Next, naval (`naval` branch):**
1. Per-ship commitments in greedy (target and turn, with a bonus for keeping them), as the first "operation" object. Measure with `tools/naval_stats.py` reversals and home unloads.
2. An archipelago generator or map where sea power decides games, to measure strength rather than mechanics.
3. Naval move filtering for MCTS, and a `landing_first_round` rule flag.
4. Viewer support for ships.

**Next, rules:** Napoleonic staging step 1 (forage limits with attrition on Risk units), measured on its own before marshals.

**Published baselines** (to read and port as agents; check licences before reusing code):
- Wolf, *An Intelligent Artificial Player for the Game of Risk* (diploma thesis, TU Darmstadt, 2005): TD(λ) evaluation features, and plan-based agents (the slides report a three-plan agent as the strongest).
- Hahn, *Evaluating Heuristics in the Game Risk* (BSc, Maastricht, 2010): ranks simple heuristics and their combinations, which makes it the most direct baseline set.
- Lütolf, TD(λ) for Risk (BSc, Basel, 2013).
- MCTS for Risk: Limér, Kalmér and Cohen (NATO STO 2020); Ferrari and Assunção (SBGames), a hybrid MCTS against a heuristic agent; Gibson, Desai and Zhao (AIIDE 2010), UCT for territory drafting; Brand and Kroon (Stellenbosch), sample evaluation in MCTS.
- Neural: graph convolutional networks with TD(λ) (arXiv 2009.06355), and expert-iteration neural MCTS for Risk (Cazenave group, Dauphine).
- Lux (Sillysoft) SDK: ships the full source of the game's bundled AIs. These are well-known strong heuristic bots and the closest thing to a standard opponent set.
