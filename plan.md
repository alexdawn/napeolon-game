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

## Evaluation function (current bottleneck)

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
6. **Rule extensions**: naval/transport ruleset (draft: `docs/rules-naval.md`, where the commitment work gets tested properly), then multi-unit-type combat, then Shogun-style mechanics (sealed bids for turn order and ninja, castles, generals with large armies).
7. **Front end**: replay viewer first, then playable UI (web via WASM or Godot via gdext).

---

# Implementation notes (phase 1, 2026-11-21)

## Built

- `crates/engine` contains:
  - Risk rules: dealing, cards (escalating or fixed bonuses, wild cards, territory bonus, forced trades, taking a player's cards when they are eliminated), single-roll attacks and blitzes, occupying, fortifying (adjacent or along a connected path), and a turn limit with adjudication.
  - The map format with a validator, and the procedural map generator.
  - The battle oracle: exact roll tables, a DP over the Markov chain for P(win), expected survivors and the full outcome distribution, and `OracleDice`, which resolves a blitz in one draw.
- `crates/ai` contains the `Agent` trait, decision traces, agent specs (`kind:key=value,...`), and the agents `random`, `passive`, `aggressive` and `greedy` (tunable, writes traces).
- `crates/arena` is the CLI (`play`, `tournament`, `bench`, `mapgen`): JSONL logs, duplicate-format tournaments run in parallel, and `results.csv`.
- `viewer/` is a static replay viewer: map, timeline, chart, action log, decision/plan panel.
- `docs/log-format.md` is the contract between engine and viewer.

## Design decisions

- **The state has no RNG.** Randomness enters `apply` only through the `Dice` trait, so agents can't see future dice or the deck order. Search can pass its own dice (sampled, bucketed, oracle).
- **Our own RNG** (xoshiro256**), pinned by a golden test, so logs replay identically across dependency upgrades. Dice, card draws, setup and each agent use separate streams.
- **Actions are micro-actions.** `legal_actions` lists canonical counts (place 1 or all; occupy with the minimum, middle or maximum; fortify half or all). `apply` accepts any legal count.
- Events go to a generic `EventSink`. `()` costs nothing in search loops and `Vec<Event>` collects them for logs.
- **Tournaments:** each deal is played in every seat rotation with the same seed. Results come back in job order, so the output doesn't depend on the thread count (there's a test for this).

## First numbers (16 threads, Twin Seas map, 4 players)

| | |
|---|---|
| state clone | ~116 ns |
| legal actions (mid-game) | ~32 ns |
| P(win) lookup | ~2 ns |
| full random game, 1 thread | ~0.4 ms (~1,260 games/s, 3.7M decisions/s) |
| random games, 16 threads | ~12,800 games/s |
| greedy games, 16 threads | ~5,200 games/s |

**Blitz resolution experiment.** Times are per blitz in ns. All methods are verified against the exact distribution with a chi-square test.

| battle | rolled dice | oracle, rebuilt each call | per-roll table | cached CDF | cached alias |
|---|---|---|---|---|---|
| 2v1 | 17 | 53 | 12 | 7.8 | 7.9 |
| 3v2 | 33 | 104 | 16 | 9.2 | 7.6 |
| 5v3 | 56 | 178 | 24 | 9.3 | 8.9 |
| 10v8 | 139 | 538 | 68 | 11.6 | 9.3 |
| 20v15 | 276 | 1,522 | 132 | 13.0 | 9.9 |
| 40v30 | 550 | 4,958 | 263 | 15.8 | 8.5 |

- The old oracle was slow only because it rebuilt the distribution on every call.
- Cached, the cost is roughly constant: 2x faster than rolling for tiny battles, up to 65x for big ones.
- The per-roll table halves the cost of rolling by using one random draw per roll instead of five dice plus sorting.
- Warming every cell up to 60x60 takes 19 ms and is done once (cells otherwise fill lazily and thread-safely).
- End to end, random playouts only get about 9% faster (407 µs down to 370 µs). Most battles are small, and random games are dominated by move generation and single-roll attacks.
- The bigger gain for search is that the cached distributions are what chance-node enumeration and bucketing need.
- Use `SampledDice` (alias) inside search, and keep `RngDice` for the real game.

First tournament (1,200 games on 3 maps): `aggressive` 0.69 > `greedy` 0.66 > `greedy:attack_threshold=0.8` 0.63 >> `passive` 0.32 > `random` 0.19, where score is 1 for first place down to 0 for last. The one-step greedy heuristic doesn't yet beat simple aggression, which makes aggression a good baseline to beat. 18% of games hit the 200-round limit.

## Parallelism and caching notes

- Tournaments are embarrassingly parallel: one game per rayon task, and it scales close to linearly. Rust rules out data races at compile time (`Send`/`Sync`), so the shared `Arc<Map>` and rules need no locks.
- For parallel MCTS, try **root parallelisation** first: independent trees whose statistics are merged at the end. Tree parallelisation with virtual loss is harder to get right. WASM builds would be single-threaded or need Web Workers.
- What's worth caching:
  - **Battle odds** (done), and whole outcome distributions (to do).
  - A **transposition table within one search**. Turns made of many small actions create many transpositions: placing on A then B reaches the same state as B then A. Either key states by a Zobrist hash, or canonicalise action order to remove most transpositions at the source.
  - **Reusing the subtree between decisions** in MCTS.
  - Incremental feature updates (territory counts already are).
- What isn't worth caching: whole states across games or turns. Army counts make exact repeats rare, so a global cache mostly costs memory. Grouping outcomes into buckets raises the hit rate within a search.

## Next

1. Python bindings (PyO3 + maturin), and TrueSkill / Plackett–Luce ratings plus SPRT in the analysis layer.
2. Add a Zobrist hash to `GameState`. Bucketed chance nodes from `BlitzSampler`'s CDFs.
3. An MCTS skeleton with pluggable backup policies (MaxN / Paranoid / BRS / scalarised), chance handling and rollouts. Its first job is to beat `aggressive`.
4. More hand-made maps (UK counties and others), and Optuna tuning of `greedy` across generated maps, testing on held-out maps.

## MCTS baseline (2026-11-21)

`crates/ai/src/mcts.rs`: open-loop UCT with a MaxN-style reward vector (`backup=paranoid` is the alternative), coarse action filtering, `aggressive` rollouts for 4 player-turns, then a share-based evaluation.

How deep the search reaches (4 players, Twin Seas map), in player-turns beyond the current one:

| iterations | ms/decision | tree mean | tree deepest (typical) | rollout end |
|---|---|---|---|---|
| 100 | 1 | 0.36 | 1.2 | ~4 |
| 500 | 5 | 0.44 | 1.5 | ~4 |
| 2,000 | 23 | 0.55 | 1.9 | ~4 |
| 10,000 | 105 | 0.74 | 2.3 | ~4 |

Tournament (480 games, 3 maps): `greedy` 0.757 > `mcts:iterations=2000` 0.472 ≈ `mcts` 0.464 > `mcts:backup=paranoid` 0.433 > `aggressive` 0.377.

- MCTS beats `aggressive` but not `greedy`.
- 4x the iterations made no measurable difference, so the bottleneck is the rollout policy and evaluation, not the budget.
- Next: greedy rollouts and a better evaluation (task brief: `docs/tasks/mcts-greedy-rollouts.md`); macro-actions so the tree reaches the next round; tree reuse within a turn.
- Outcome bucketing (explicit chance nodes) reduces noise and makes decisions depend on how the battle went, but it adds branching, so it doesn't deepen the tree. It's low priority while the estimates are biased; revisit together with macro-actions.

## MCTS with greedy rollouts / priors (2026-11-22)

Task brief: `docs/tasks/mcts-greedy-rollouts.md`. New `MctsConfig` options (defaults reproduce the old agent exactly; checked against pre-change logs):
`rollout_policy` (`aggressive` | `greedy` | `random`), `rollout_epsilon`, `selection` (`uct` | `puct`), `expansion` (`random` | `prior`, UCT only), `prior_temperature`, `c_puct`, and the stretch option `eval` (`shares` | `regions`, plus `w_regions`).
`GreedyAgent` now has a policy API (`choose`, `score_actions`), a shared odds table, and builds notes only when tracing. Its logs are pinned by a golden hash test (`greedy_log_matches_golden`).
Tools: `arena search-bench` (µs per iteration, depth, per-call costs), `tools/depth_stats.py`, `tools/turn_times.py`.

**Cost** (idle machine, 1 thread, twin-seas, 200 positions):

| config | µs/iter | ms/decision | tree depth | tree turns | horizon |
|---|---|---|---|---|---|
| `mcts` (aggressive rollouts) | 11.5 | 5.7 | 3.79 | 0.47 | 4.3 |
| `rollout_policy=greedy` | 19.0 | 9.5 | 3.76 | 0.45 | 4.2 |
| `rollout_policy=random` | 9.5 | 4.8 | 3.68 | 0.42 | 4.4 |
| `selection=puct,rollout_policy=greedy` | 19.6 | 9.8 | 4.74 | 0.48 | 4.2 |
| same, `rollout_turns=0` | 2.1 | 1.0 | 4.54 | 0.42 | 0.4 |
| same, `rollout_turns=8` | 38.4 | 19.2 | 4.83 | 0.51 | 7.5 |

Per call: state clone 141 ns, `legal_actions` 65 ns, aggressive act 93 ns, greedy `choose` 249 ns, `score_actions` 231 ns. Greedy rollouts cost about 1.7x aggressive. `perf` was unavailable (`perf_event_paranoid=4`).
Wait per AI turn for a human (`puct`, greedy rollouts, `rollout_turns=8`, 500 iterations): mean 0.12 s, p90 0.2 s, max 0.7 s.

**Tournaments** (4 maps: twin-seas, gen-1-42, gen-2-42, japan-provinces; 4 players; duplicate format; 40 deals unless noted). P = `mcts:selection=puct,rollout_policy=greedy`. Scores are comparable only within a run.

| run | result (score ± se) |
|---|---|
| A | greedy 0.927±.008, `rollout_policy=greedy` 0.409±.013, `rollout_policy=greedy,rollout_epsilon=0.1` 0.350±.012, mcts 0.315±.011 |
| B | greedy 0.777±.012, P 0.532±.015, mcts 0.430±.012, `selection=puct` 0.261±.012 |
| C (iterations) | P@200 0.658±.016, greedy 0.632±.015, P@2000 0.438±.016, P@500 0.433±.016, mcts 0.334±.013 |
| D (rollout_turns) | P,8 0.736±.017 > P,4 0.600±.018 > P,2 0.498±.018 > mcts 0.391±.015 ≈ greedy 0.390±.016 ≈ P,0 0.375±.017 |
| E (rollout_turns=8; 20 deals) | P@500 0.607±.021, P@200 0.553±.020, P@1000 0.551±.021, greedy 0.289±.017 (0 wins) |
| F (eval; 20 deals) | greedy 0.702±.018, P+`eval=regions` 0.514±.021, mcts 0.401±.018, P 0.383±.021 |
| H1 (2 greedy vs 2 P) | **P 0.670±.010** (356 wins) vs greedy 0.330±.009 (10 wins); P wins on every map (0.61–0.73) |
| H2 (2 greedy vs 2 mcts) | greedy 0.516±.011 vs mcts 0.484±.009 |
| H1-fixed (`card_bonus=fixed`) | **P 0.707±.008** (542 wins) vs greedy 0.293±.009 (86 wins); 12 of 640 hit the turn limit |
| H2-fixed (`card_bonus=fixed`) | mcts 0.595±.008 vs greedy 0.405±.012 |

Search depth (traced games): tree mean 0.6–0.8 player-turns ahead (max ~1.5–2.0), mean depth 4–5 decisions, rollouts end ~4.3 turns ahead (7.5 with `rollout_turns=8`).

**Conclusions.**
- Search beats greedy head-to-head once rollouts and priors use greedy: 0.670 vs 0.330, up from about even for the old `mcts`. In 1-greedy-vs-3-MCTS fields, greedy still often comes first, because the MCTS players fight each other (a kingmaking effect). So head-to-head is the cleaner test.
- Nearly all of the value comes from rollouts: the score rises at every step from 0 to 8 rollout turns, and with no rollout (evaluation only) it's no better than greedy. The share-based evaluation is the bottleneck. `eval=regions` already gains about 4 SE.
- It doesn't scale with budget. At `rollout_turns=4`, more iterations hurt (200 > 500 ≈ 2000): PUCT follows the greedy priors at low budget, then trusts biased Q values. At `rollout_turns=8` the drop is gone, but 1000 iterations is no better than 500.
- Priors only help together with greedy rollouts. PUCT with aggressive rollouts is the worst variant (the priors and the rollouts disagree). Epsilon-random rollouts hurt.
- The search advantage holds under fixed card values (H1-fixed, H2-fixed): P scores 0.707 vs greedy, and even the old `mcts` beats greedy (0.595). Games are much more decisive (2% hit the turn limit, against about 40% with escalating cards). Greedy is relatively weaker here.
- The rules matter. With escalating cards, a mid-game trade is worth 8–15 turns of income, and MCTS learns to turtle and cash in. MCTS never holds cards back (0 of 104 optional trades): the trade prior is about 1, the rollouts always trade, and only the best set is offered.
- Next: a better evaluation (regions, cards in hand, the escalation counter); card-holding actions with rollouts that hold; macro-actions and tree reuse to reach the next round.

## MCTS card holding (2026-11-23)

**Options added** (`crates/ai/src/mcts.rs`). All default to the old behaviour, and default logs are byte-identical.
- `trade_sets=distinct`: offer one trade per distinct set value, not only the best set.
- `trade_prior=m`: a trade's prior is the best placement's score + m + 0.15 × (gain − best gain). Previously trades had a prior of about 1, so PUCT never explored placing instead.
- `rollout_trade=forced|full_value`: rollouts hold cards until forced (or until a 10-set under fixed values) instead of always trading.
- `w_cards=w`: cards in hand count as w × expected armies in the evaluation's army share.

**Arena changes.** `--resume` reuses finished games (a `.done` record per game, or the game is rebuilt from its log). The scheduler now skips seat rotations that repeat an earlier seating. In 2-vs-2 fields with 4 seats, half the rotations were duplicates, so the earlier H1/H2 standard errors are too small by about √2. Their scores are unaffected.

**Tournaments.** Head-to-head 2 vs 2 against P, on the same 4 maps, with fixed card values unless noted. 40 deals = 640 games, 20 deals = 320. ALL = `trade_sets=distinct,trade_prior=0,rollout_trade=forced,w_cards=0.5`. *Held* = the share of optional trade opportunities (a valid set, hand below 5) where the agent placed instead of trading. P holds 0% in every run.

| variant vs P | deals | score ± se | held |
|---|---|---|---|
| ALL | 40 | 0.504±.014 | 42% |
| ALL, escalating | 40 | 0.510±.015 | 38% |
| `trade_prior=0,rollout_trade=forced` | 40 | 0.490±.015 | 35% |
| `trade_prior=0,rollout_trade=forced`, escalating | 20 | 0.478±.021 | 18% |
| `w_cards=0.5` | 40 | 0.503±.014 | 0% |
| ALL with `rollout_trade=full_value` | 40 | 0.494±.015 | 47% |
| `rollout_trade=forced` only | 20 | 0.482±.021 | 0% |
| `trade_prior=0` only | 20 | 0.509±.021 | 45% |
| ALL, `w_cards=0.25` | 20 | 0.477±.021 | 38% |
| ALL, `w_cards=1` | 20 | 0.487±.021 | 52% |
| ALL, `trade_prior=-1` | 20 | 0.472±.021 | 99% |
| ALL, `trade_prior=1` | 20 | 0.507±.021 | 1% |
| ALL vs greedy (not P) | 20 | **0.676±.018** | 16% |

**Conclusions.**
- When to trade doesn't matter in this engine. Behaviour ranges from never holding (`trade_prior=1`) to almost always holding (`trade_prior=-1`, which trades only when forced). Every score is within 1.4 SE of 0.5. Pooled over the fixed-value variants, the score is 0.493±0.006. Holding only delays trades: the total number of trades and the armies per trade barely change. Holding mostly turns optional trades into forced ones a turn or two later.
- Only the prior changes root behaviour. `rollout_trade` and `w_cards` alone leave the hold rate at 0%. The value differences they create are too small for the search to overturn a strong prior within 500 iterations.
- The options cost nothing. ALL against greedy scores 0.676, matching P's 0.707 in H1-fixed. That sits within noise, given H1's understated SE.
- The search sees every hand and the deck order is drawn fresh in each rollout. A held set never loses value under fixed cards, and under escalating cards the timing effect is swamped by the rest of the game. A real gain would need a reason to hold, such as defending a set bonus, timing for an elimination, or hiding hand strength. Holding becomes worth revisiting only with hidden-hand determinization or rules that reward timing.
- Keep the defaults. `trade_sets=distinct` and `trade_prior` stay available as behaviour knobs (for example, a "hoarder" personality), not as strength gains.
