# Implementation notes and results

What has been built, measured and concluded, in date order. Goals, techniques and the roadmap stay in `plan.md`; its "Status and next steps" section is the current to-do list.

## Standard analysis setup (since 2026-11-27, branch `difficulty`)

Use this for routine experiments unless a question needs something else; the dated sections below used other setups and say so.

- **Maps:** twin-seas, gen-1-42, gen-2-42, japan-provinces; 4 players.
- **Rules:** the standard rules, `RulesConfig::standard()`: the defaults with **fixed card bonuses**. The arena and the play server use them when no rules are given, and any `--rules` JSON without `card_bonus` means fixed cards. Escalating cards stay available (`{"card_bonus":"escalating"}`), but are no longer a main mode until a mercenaries mechanic replaces them. `RulesConfig::default()` in the engine is still escalating, so stored rules, golden logs and tests keep their meaning.
- **Field:** greedy (the simple reference: heuristics against planning), wolf (the plan-based literature baseline and the strongest heuristic), and P = `mcts:selection=puct,rollout_policy=greedy,eval=learned` (search, 500 iterations). With 4 seats the fourth is the agent under test (or a second greedy for a baseline). hahn, aggressive, passive and random stay in the code for tests and as occasional references, but are not in the default fields; aggressive's style may come back as a personality.
- **Game counts** (duplicate format, every seat rotation): heuristic-only fields 50 deals per map (800 games with 4 distinct agents; seconds); fields with MCTS 12 deals per map (192 games, about 3–10 minutes on 15 threads) for screening, 24–48 for conclusions. Standard errors: ±0.017 on a 0.5 rate at 800 games, ±0.035 at 192.
- **Output:** `--logs --no-trace`, logs gzipped (`pigz`), `results.csv` kept; summaries to files.
- **Difficulty calibration** uses the same maps and rules with a greedy stand-in marked as human (`greedy:human=LEVEL`) against field H (greedy neutral, wolf neutral, greedy vengeful) and field M (P, greedy, wolf, all neutral); see docs/attitudes.md.

## Phase 1: engine, agents, arena (2026-11-21)

### Built

- `crates/engine` contains:
  - Risk rules: dealing, cards (escalating or fixed bonuses, wild cards, territory bonus, forced trades, taking a player's cards when they are eliminated), single-roll attacks and blitzes, occupying, fortifying (adjacent or along a connected path), and a turn limit with adjudication.
  - The map format with a validator, and the procedural map generator.
  - The battle oracle: exact roll tables, a DP over the Markov chain for P(win), expected survivors and the full outcome distribution, and `OracleDice`, which resolves a blitz in one draw.
- `crates/ai` contains the `Agent` trait, decision traces, agent specs (`kind:key=value,...`), and the agents `random`, `passive`, `aggressive` and `greedy` (tunable, writes traces).
- `crates/arena` is the CLI (`play`, `tournament`, `bench`, `mapgen`): JSONL logs, duplicate-format tournaments run in parallel, and `results.csv`.
- `viewer/` is a static replay viewer: map, timeline, chart, action log, decision/plan panel.
- `docs/log-format.md` is the contract between engine and viewer.

### Design decisions

- **The state has no RNG.** Randomness enters `apply` only through the `Dice` trait, so agents can't see future dice or the deck order. Search can pass its own dice (sampled, bucketed, oracle).
- **Our own RNG** (xoshiro256**), pinned by a golden test, so logs replay identically across dependency upgrades. Dice, card draws, setup and each agent use separate streams.
- **Actions are micro-actions.** `legal_actions` lists canonical counts (place 1 or all; occupy with the minimum, middle or maximum; fortify half or all). `apply` accepts any legal count.
- Events go to a generic `EventSink`. `()` costs nothing in search loops and `Vec<Event>` collects them for logs.
- **Tournaments:** each deal is played in every seat rotation with the same seed. Results come back in job order, so the output doesn't depend on the thread count (there's a test for this).

### First numbers (16 threads, Twin Seas map, 4 players)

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

### Parallelism and caching notes

- Tournaments are embarrassingly parallel: one game per rayon task, and it scales close to linearly. Rust rules out data races at compile time (`Send`/`Sync`), so the shared `Arc<Map>` and rules need no locks.
- For parallel MCTS, try **root parallelisation** first: independent trees whose statistics are merged at the end. Tree parallelisation with virtual loss is harder to get right. WASM builds would be single-threaded or need Web Workers.
- What's worth caching:
  - **Battle odds** (done), and whole outcome distributions (to do).
  - A **transposition table within one search**. Turns made of many small actions create many transpositions: placing on A then B reaches the same state as B then A. Either key states by a Zobrist hash, or canonicalise action order to remove most transpositions at the source.
  - **Reusing the subtree between decisions** in MCTS.
  - Incremental feature updates (territory counts already are).
- What isn't worth caching: whole states across games or turns. Army counts make exact repeats rare, so a global cache mostly costs memory. Grouping outcomes into buckets raises the hit rate within a search.

### Next (as planned after phase 1)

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

## Learned evaluation (2026-11-24)

The step from "Evaluation function" above: logistic regression of the outcome on position features, from the logged games.

**Pipeline.**
- `ai::features` computes 19 map-independent features per player: territory, army and income shares, log army share, region score, bonus owned / near / at risk, frontier ratio, interior armies, frontier territories, vulnerable territories, attack targets, max stack, fragmentation, cards, card armies, weak neighbours' cards, and turn order.
- `arena features <logs>` rebuilds each game from its events, checks the board against every `turn_end` line, and writes one row per living player every 4 player-turns. 5,400 games replay in 3 s with no divergence.
- `tools/fit_eval.py` fits a conditional logit, `P(p wins) = softmax over living players of w · f(p)`, with Newton's method. Each game has total weight 1. It reports held-out games (20%), leave-one-map-out, progress buckets, and drop-one and single-feature ablations.
- MCTS `eval=learned` evaluates the same softmax, so the leaves get win probabilities, not shares. The built-in weights come from the full fit. `eval_file=weights.json` loads another fit, and `eval_scale` sharpens or flattens it. Cost: about 2.6 µs per evaluation.

**Data.** The 3,160 logged MCTS games (cards runs), plus 2,240 new mixed-agent games (`runs/mixed.sh`: greedy, greedy 0.8, aggressive, passive, random and MCTS@100 on all 7 maps, both card rules): 1.66M rows.

**Fit** (held-out mean log loss of the eventual winner; uniform is 1.29):

| | all positions | first quarter | last quarter | top-pick accuracy |
|---|---|---|---|---|
| `eval=shares` (current) | 0.972 | 1.263 | 0.637 | 0.665 |
| `eval=regions` | 0.949 | | | 0.653 |
| learned | **0.805** | 1.216 | 0.372 | 0.676 |

- It holds on every left-out map. Twin-seas gains least (1.102 → 1.039): with only the 4 MCTS maps in training it gained nothing there, so the extra maps in the mixed games mattered.
- Largest weights (× sd): log army share 0.60, income share 0.42, cards 0.24, card armies 0.21, vulnerable −0.19, frontier territories −0.18, region score 0.17, frontier ratio 0.15, bonus owned −0.14 (it overlaps income), territory share 0.13, turn order −0.12.
- Dropping income, turn order, card armies or cards hurts most. Region score adds nothing beyond the rest.
- **The weights depend on who is playing.** Fitted on mixed games and tested on MCTS games, the gain over shares is only 1.110 → 1.084 (0.88 when trained on MCTS games), and the reverse is the same. The signs agree. MCTS games put more weight on army and frontier strength, mixed games more on territory and spread.

**Tournaments** (2 vs 2, fixed cards, 4 maps, 40 deals = 320 games; P = `mcts:selection=puct,rollout_policy=greedy`):

| run | result (score ± se, wins) |
|---|---|
| L0 P, `rollout_turns=0` vs greedy | 0.507±.015 (172 v 140): ties, as before |
| L1 P, `rollout_turns=0,eval=learned` vs greedy | **0.556±.016** (218 v 88) |
| L3 same at 2,000 iterations vs greedy | **0.581±.016** (240 v 64) |
| L4 same with MCTS-only weights vs greedy | **0.588±.015** (212 v 81) |
| L2 P+`eval=learned` vs P | **0.546±.017** (233 v 63) |
| L5 P+`eval=learned,rollout_turns=2` vs P (4 turns) | 0.432±.017 (180 v 133) |

**Against the success criteria.**
- `rollout_turns=0` with the new evaluation beats greedy: yes (L1). The old evaluation only ties (L0).
- More iterations help: probably. 500 → 2,000 gives +0.025 (about 1.1 SE) and 240 wins against 218. That's the right direction, where before it went the wrong way, but it needs a bigger run to confirm.
- P with the new evaluation beats P: yes (L2), and it wins 3.7 times as many games.
- Bonus, shorter rollouts at equal strength: no (L5). Two rollout turns lose to four even with the new evaluation, and save only about 22% of the time per game.

**Next.**
- Refit on MCTS-vs-MCTS games: L4 suggests the search wants its own population's weights. Then iterate: play with `eval=learned`, log, refit (fitted value iteration).
- TD targets in place of final outcomes (less dice noise), and an L2 run with MCTS-only weights.
- Confirm iteration scaling with 2,000 vs 500 head-to-head at the default rollout length.
- Add escalating-card runs (all of the above used fixed cards).

## External baselines: Hahn and Wolf (2026-11-24)

**Agents.**
- `hahn` is a port of Hahn, *Evaluating Heuristics in the Game Risk* (Maastricht BSc, 2010). All 18 supply/attack/reinforce combinations are options; the default is the paper's best, 332. Where our rules differ: it trades its best card set whenever possible (the paper has no cards), and Border Reinforce makes one fortify move (the paper allowed several).
- `wolf` is a **reconstruction** of Wolf, *An Intelligent Artificial Player for the Game of Risk* (TU Darmstadt diploma thesis, 2005), from the thesis slides only (the thesis isn't online):
  - the BEP simulates each candidate move and scores it with a linear evaluation; blitzes are scored by expectation over winning and losing;
  - placement is "One-Max" (all reinforcements on one territory), as in Wolf's benchmark player;
  - the EEP adds a target continent and the Player Elimination, Continent Conquering and Australia plans, the last generalised to the region with the fewest entrances.

  The features follow Lütolf's TD(λ) thesis (Basel, 2013): territories², income, enemy neighbours, friendly neighbour pairs, largest cluster (territories and armies), border balance, armies and cards. The weights are hand-set. `wolf:plans=false` gives the BEP.

**Replicating Hahn** (2-player round robin of all 18 configurations, 4 maps, fixed cards, 2,400 games):
- His main findings reproduce. Attack: High Chance > Full Force > Random, across all supply and reinforce choices. Supply: Border and BSR beat Random.
- Differences: Border Supply edges out BSR here (232 is best at 0.782, against 0.684 for the paper's 332), and Border Reinforce clearly helps where the paper found it marginal. Our cards and single fortify move are the likely reasons.

**Head-to-head** (2 vs 2, fixed cards, twin-seas, gen-1, gen-2, japan; Hahn = 232; P = `mcts:selection=puct,rollout_policy=greedy`):

| match | score ± se (wins) |
|---|---|
| Hahn vs greedy | 0.551 ± .009 (452 v 341) |
| Wolf vs greedy | 0.572 ± .010 (536 v 259) |
| Wolf vs aggressive | 0.553 ± .010 (529 v 270) |
| Wolf vs Hahn | 0.582 ± .010 (572 v 228) |
| Wolf vs P, `rollout_turns=0,eval=learned` | 0.557 ± .021 (91 v 69) |
| P, `eval=learned` vs Wolf | **0.634 ± .020** (132 v 27) |
| P, `eval=learned` vs Hahn | **0.633 ± .020** (132 v 28) |

In a 6-agent field (400 games): aggressive 0.649, wolf 0.570, wolf without plans 0.544, greedy 0.515, hahn (332) 0.441, hahn with Full Force 0.242.

**Conclusions.**
- Both published designs beat our hand-written greedy. The Wolf reconstruction is our strongest heuristic agent; its plans help, though far less than the jump on Wolf's slides (1.2 → 78 rating points).
- MCTS with the learned evaluation and rollouts beats both baselines clearly, by almost 5 to 1 in wins. That's the external reference point the earlier results lacked.
- **Without rollouts, MCTS loses to Wolf.** A one-ply player with a hand-weighted evaluation and plans outplays 500 iterations of search on our learned evaluation alone. Wolf's features (largest cluster, friendly pairs, border balance, target continent) probably carry information ours doesn't. Next: add them to `ai::features`, refit (with Hahn and Wolf games in the data for diversity), and repeat the `rollout_turns=0` test against Wolf.

## Turn-limit scoring, more eval tests, learned evaluation v2 (2026-11-24)

**Adjudication.** A game reaching the round limit (200) ranks the survivors by territories, then armies, then seat. The result records no winner, but tournament scores used those placements, and the eval fit labelled the territory leader as the winner. That rewards holding territory at round 200, not winning. Changes:
- `arena tournament` prints two more scores: **draw** (a turn-limit game is a draw among its survivors, each getting the mean of the places they span) and **decisive** (conquest games only, with the seat-game count). The `score` column is unchanged for comparability.
- `tools/rescore.py` recomputes all three from any `results.csv`.
- `arena features` writes a `target` column: 1 for the conquest winner; in a turn-limit game, 1/k for each of the k survivors. `tools/fit_eval.py` fits these soft targets by default (`--target won` gives the old labels).

Rescored runs:

| run | adjudicated | draw | decisive (seat-games) |
|---|---|---|---|
| E1 (escalating): learned vs P | 0.674 ± .020 | **0.558 ± .012** | 0.651 (86) |
| L2 (fixed): learned vs P | 0.546 | 0.542 | 0.547 (592) |
| cards-all-esc: card-holding "ALL" variant vs P | 0.510 | **0.492** | 0.466 (176) |

Fixed-card results barely move, since about 2% of games hit the turn limit. Under escalating cards (40–70% hit the limit) adjudication inflated the learned eval's gain and created the card-holding variant's apparent edge.

**More tests of the v1 evaluation** (P = `mcts:selection=puct,rollout_policy=greedy`, against P):

| run | adjudicated | draw | wins |
|---|---|---|---|
| E1: escalating cards, 160 games (117 hit the turn limit) | 0.674 ± .020 | 0.558 ± .012 | 34 v 9 |
| E2: weights fitted on MCTS games only, fixed cards, 320 games | 0.532 ± .017 | | 233 v 63 |
| E3: US, GB and Europe maps (no MCTS training games there), fixed cards, 120 games | 0.539 ± .029 | 0.523 ± .028 | 81 v 19 |

- The gain holds under escalating cards and on the new maps, though it's smaller under draw scoring.
- MCTS-only weights are no better than the combined weights head-to-head (0.532 vs 0.546), so the hint from L4 didn't hold.

**Learned evaluation v2.**
- **Features:** six more, taken from the Wolf and Lütolf evaluation players: largest cluster (territories and armies), friendly pairs, border balance, and Wolf's target continent (share owned, enemy armies in it). 25 in all.
- **Data:** the v1 data plus 2,240 mixed games with Hahn and Wolf variants (`runs/mixed2.sh`), the Hahn/Wolf head-to-heads and E1/E2: 8,440 games, 2.0M rows.
- **Target:** soft (turn-limit games are draws).

Held-out log loss (soft targets, so not comparable with v1's numbers): shares 1.083, v1's 19 features refitted 0.984, **v2 0.971**.
- It improves on every left-out map.
- Border balance is the third most useful feature after dropping it (income and card armies come first). Cluster and friendly pairs help a little; the target continent adds nothing.

| no rollouts (`rollout_turns=0`), fixed cards, 2 vs 2 | v1 | **v2** |
|---|---|---|
| vs Wolf (160 games) | 0.443 ± .021 (69 v 91) | **0.520 ± .021** (91 v 68) |
| vs greedy (v1: 320 games; v2: 640) | 0.556 ± .016 | **0.588 ± .015** (238 v 78) |

The refit turns the loss to Wolf into a small win and widens the margin over greedy. v2 is now the built-in `eval=learned`.

**Next:** P with v2 against P with v1 at the default rollout length (a long run); iteration scaling (2,000 vs 500); refitting on games where MCTS uses v2 (the population loop).

**Long runs with v2** (fixed cards, 4 maps, 2 vs 2, P = `mcts:selection=puct,rollout_policy=greedy`):

| run | score ± se | draw | wins |
|---|---|---|---|
| P+v2 vs P+v1 (320 games) | 0.496 ± .015 | 0.496 | 157 v 154 |
| P+v2 at 2,000 iterations vs 500 (160 games) | **0.595 ± .020** | 0.601 | 100 v 53 |

- **v2 only helps without rollouts.** At the default rollout length, v2 and v1 tie, so the 4-turn greedy rollouts wash out the difference between the two evaluations. The v2 gain shows only at `rollout_turns=0` (vs Wolf 0.443 → 0.520, vs greedy 0.556 → 0.588), which makes the evaluation the thing to improve if shorter rollouts are the goal.
- **More iterations now help.** 2,000 iterations beat 500 by 0.595 (about 4.5 SE), where with the share-based evaluation more iterations made no difference or hurt (run C). This completes the success criteria from plan.md's evaluation section, except shorter rollouts at equal strength.

## Napoleonic step 1: forage (2026-11-24)

Branch `napoleonic`. Rules in `docs/rules-napoleonic.md` ("Supply: forage limits", implemented paragraph).

**Built.**
- `RulesConfig.forage` (`enabled`, `base` 3, `bonus_scale` 2, `divisor` 4, `winter_every` 0, `winter_factor` 0.5). Left out of serialised configs when default, so existing logs are unchanged (golden and logs-identical tests pass).
- `GameState::forage_limit(t)` and `attrition_for(t, armies)`. Attrition at the end of the owner's turn, emitted as an `attrition` event (log format, `arena features` replay, arena replay test and the viewer all handle it).
- Agents: greedy charges a placement the attrition it would add over 2 turns, at `loss_cost` per army (`forage_weight`), and its fortify relieves the territory furthest over its limit first, never overfilling the destination. Wolf subtracts next turn's attrition in its evaluation (`w_attrition`). Hahn (a faithful port) and aggressive ignore forage.
- `tools/forage_stats.py`: largest stack, armies over the limit, spread, and attrition against combat losses.

**Experiment.** Greedy, aggressive, hahn and wolf in every game; twin-seas, gen-1-42 and japan-provinces; 30 deals (360 games) per row. Attrition at the end of the owner's turn and greedy placing whole pools (the first version; see the follow-up below).

| run | turns | turn limit | mean largest stack (median game) | armies over limit | attrition / combat losses per game |
|---|---|---|---|---|---|
| fixed cards, forage off | 89 | 2% | 434 (6.5) | 23% | 0 / 689 |
| fixed, forage on | 84 | 0% | 12.6 (5.0) | 8% | 101 / 681 |
| fixed, on + winter every 4 | 89 | 0% | 12.2 (5.0) | 9% | 121 / 703 |
| fixed, tight (base 2, divisor 2) | 89 | 0% | 6.5 (4.2) | 5% | 126 / 698 |
| escalating cards, forage off | 104 | 8% | 1,095 (11.8) | 50% | 0 / 3,121 |
| escalating, forage on | 74 | 1% | 31.4 (9.8) | 19% | 518 / 1,165 |

"Armies over limit" uses the default limits for the forage-off runs too, so the rows compare.

Scores (fixed cards, off → on): aggressive 0.650 → 0.596, wolf 0.516 → 0.508, greedy 0.444 → 0.477, hahn 0.391 → 0.419. Aggressive, which ignores forage, takes nearly all the attrition (91 armies per game; greedy 4, hahn 2, wolf 4). With escalating cards, card trades drop big piles that greedy's penalty doesn't stop (attrition per game: aggressive 159, greedy 156, wolf 128, hahn 75).

**Conclusions.**
- It does what it was meant to: the runaway stacks of long games are gone (mean largest stack 434 → 13, and 1,095 → 31 with escalating cards), armies spread out, and stalemates mostly end (turn-limit games 8% → 1% with escalating cards, games 30% shorter). In short decisive games (fixed cards) the typical game barely changes: the median game's largest stack only falls from 6.5 to 5.
- Ignoring forage costs: aggressive loses its lead and the forage-aware agents gain, so the rule rewards spreading out as intended.
- Winter changes little at these settings; the tight variant halves stacks again without lengthening games.
- Greedy's placement penalty is weak against big card trades. A placement that splits a large pool over several territories (not one Place of the whole pool) would fix most of it.

**Open questions for step 2 (marshals).**
- Forage with marshals: the train (+4) only where a marshal stands makes armies the one way to concentrate, but with no marshals yet, every concentration bleeds. Should step 2 come with the forage defaults loosened (base 3 assumes garrison-sized stacks)?
- Placement granularity: agents place the whole pool at once; with forage (and later a 6-unit garrison cap) a "split the pool" placement action or macro is needed.
- Per-territory forage values on real maps (Napoleonic Europe), instead of the region-bonus proxy.
- Turn order for attrition: end of the owner's turn means a player can overstack, attack, and only pay for what is left. Intended ("concentrate for battle"), but worth confirming once marshals exist.

### Follow-up: pool splitting, attrition timing, Europe values (2026-11-24)

**Pool splitting.** Under forage, greedy places part of its pool and decides again with the rest (`GreedyAgent::place_count`): on each territory, the larger of its forage headroom and the armies its easiest attack needs to reach `attack_threshold` (attacking armies leave on a conquest). With forage off it still places the whole pool (golden test). MCTS's coarse action set also offers greedy's split placement on each border territory when forage is on.

Same fields, maps and seeds as above, escalating cards, attrition at end of turn (so only the splitting changed):

| | greedy attrition / game | greedy score | all attrition / game | mean largest stack | turns |
|---|---|---|---|---|---|
| whole pool (before) | 156 | 0.481 | 518 | 31.4 | 74 |
| split pool | **75** | **0.534** (now first) | 270 | 19.7 | 67 |

**Attrition timing** (`attrition_timing`; escalating cards unless noted; seat scores are mean score by seat, 1 first to 0 last; 360 games each, so a seat's standard error is about 0.02):

| timing | turns | turn limit | mean largest stack | attrition / combat per game | greedy attrition | seat scores (0, 1, 2, 3) |
|---|---|---|---|---|---|---|
| forage off | 104 | 8% | 1,095 | 0 / 3,121 | 0 | .475 .517 .514 .494 |
| end_of_turn | 67 | 0% | 19.7 | 270 / 1,128 | 75 | .518 .491 .478 .514 |
| **start_of_turn** (default) | 73 | 1% | 35.2 | 402 / 1,206 | 179 | .471 .528 .496 .505 |
| end_of_round | 74 | 1% | 36.9 | 557 / 1,292 | 211 | .496 .489 .483 .531 |
| start_of_turn, fixed cards | 88 | 0% | 11.1 | 76 / 704 | 5 | .494 .529 .499 .478 |

- **Seat fairness:** no timing shows a seat effect beyond the forage-off baseline's own spread (all within about ±0.03, 1.5 SE). The end_of_round unfairness (last seat pays for fresh placements at once) doesn't show in these fields; the last seat even scored best. It still stays a low-priority option, reasonable only with a varying turn order.
- **start_of_turn** lets a concentration placed and used in the same turn go free. Stacks are larger (35 vs 20) and attrition higher than end_of_turn, since what's left after attacking has the opponents' turns to be reduced or not, and pays only then.
- Greedy pays more under start_of_turn (179 vs 75 per game), and its score drops back to mid-field. A likely reason: opponents now attack before paying, so greedy faces bigger enemy stacks, and its "armies the easiest attack needs" grows with them. Greedy's placement penalty charges attrition as if paid right after its own turn; a timing-aware penalty (charge only what will still stand at the start of its next turn, after its own attacks) is the next fix.

**Europe forage values** (hand-set, `docs/rules-napoleonic.md`) against the formula on the same map; forage on, start_of_turn, escalating cards, 40 deals (160 games):

| map values | turns | turn limit | mean largest stack | attrition / combat per game | where attrition falls (top 3) |
|---|---|---|---|---|---|
| formula | 123 | 8% | 64.6 | 1,429 / 2,094 | Aragon and Catalonia 36%, Aquitaine 11%, Languedoc 11% |
| hand-set | 116 | 5% | 55.4 | 1,184 / 2,138 | Aquitaine 15%, Languedoc 14%, Aragon and Catalonia 13% |

Most attrition comes from the stand-off across the Pyrenees, the map's main chokepoint into Iberia. With hand values the dry south (Aragon 4, Languedoc 4) shares it with Aquitaine (5) instead of Aragon (formula 4, but the single gate) taking a third. Greedy still loses 633 armies a game to attrition on this map (its "attack need" against big stacks across a chokepoint keeps growing), which is the same timing-aware placement fix as above.

### Follow-up: greedy placement under start-of-turn attrition (2026-11-24)

Three changes to greedy's forage placement, all forage-only (land and forage-off logs unchanged):
- The attrition charge counts only armies expected to remain after greedy's own attack from the territory (`standing_after_attack`): armies that attack leave with probability P(win).
- Interior territories are placement candidates too (before, only borders), so a big pool can be spread where there is room.
- Placements are compared by their **gain** (attack gain, defence only for armies within the forage room, minus attrition) rather than by the absolute stack score, which kept piling onto saturated borders.

Escalating cards, start_of_turn attrition, same fields, maps and seeds as above (360 games):

| version | greedy attrition / game | greedy wins | greedy score | all attrition / game | turns |
|---|---|---|---|---|---|
| before (pool splitting only) | 179 | 113 | 0.499 | 402 | 73 |
| + attrition only on what stays | 150 | 115 | 0.514 | 355 | 72 |
| + interior candidates (alone: no change) | 150 | 115 | 0.514 | 354 | 72 |
| + gain-based placement scores | **55** | **136** (most) | 0.536 | 229 | 64 |

`forage_weight` 3 or 6 instead of 1 changed little (158 and 126); the problem was the absolute scores, not the penalty size. With fixed cards greedy moves from 0.457 to 0.473 (aggressive 0.569 and wolf 0.576 lead that field).

## Napoleonic step 2: marshals, first version (2026-11-24)

Rules as implemented: `docs/rules-napoleonic.md`, "Marshals: implemented (step 2)". Tools: `tools/marshal_stats.py` (battles by class, army sizes, marshals lost, levels).

**Experiment.** Forage on (start_of_turn), twin-seas, gen-1-42 and europe-napoleonic, 30 deals per row.

| run | turns | turn limit | army-army / army-garrison / skirmish battles per game | mean largest stack | mean fielded army | attrition / combat per game | scores |
|---|---|---|---|---|---|---|---|
| mixed field, escalating, marshals off | 72 | 3% | 0 / 0 / 413 | 37.6 | - | 481 / 900 | greedy .574, wolf .566, aggressive .441, hahn .419 |
| mixed field, escalating, marshals on | 212 | 19% | 4.8 / 57.7 / 298 | 30.1 | 10.5 | 2,643 / 1,264 | **greedy .922**, wolf .398, aggressive .393, hahn .287 |
| mixed field, fixed, marshals off | 75 | 0% | 0 / 0 / 333 | 14.0 | - | 98 / 592 | wolf .589, aggressive .567, greedy .478, hahn .367 |
| mixed field, fixed, marshals on | 193 | 14% | 2.8 / 44.3 / 319 | 19.5 | 6.2 | 1,252 / 1,044 | greedy .672, wolf .618, aggressive .419, hahn .292 |
| greedy only, escalating, marshals off | 78 | 1% | 0 / 0 / 487 | 20.3 | - | 365 / 1,351 | |
| greedy only, escalating, marshals on | 137 | 1% | 21.3 / 204 / 302 | 15.1 | 7.7 | 733 / 1,861 | |

(Mixed field: greedy, aggressive, hahn and wolf in every game, 360 games; greedy only: greedy against greedy with attack threshold 0.7, 180 games. Attacker win rates with marshals on: army-army 76–93%, army-garrison 69–95%, skirmishes 70–85%.)

**What it shows.**
- **Two scales of war appear when everyone uses armies.** In the greedy-only field: about 21 army-against-army battles and 204 army-against-garrison battles a game alongside 302 garrison skirmishes, games about 75% longer (137 vs 78 turns) but still decisive (1% turn limit). Marshals are lost often (55 a game), mostly by having their territory taken.
- **Agents that ignore marshals are crippled.** Hahn, wolf and aggressive never march, so their main force sits in immobile armies (their initial armies hold all but one unit of their biggest stacks, and mustering fills armies after the 6-unit garrison) and they can only attack with 6-unit garrisons. Greedy scores 0.922 against them (escalating) and 0.672 (fixed), and games drag on (19% and 14% at the turn limit).
- **Attrition is too high.** Greedy loses 1,893 armies a game to attrition in the mixed field (733 a game in the greedy-only field, against 365 with marshals off): mustering fills armies on its territories beyond what they can feed, and an army only moves when a target is in reach. (The attrition counts are exact.)
- Levels: supply slightly more often than movement (5,767 vs 4,958 in the greedy-only field), because armies are often over their limit.

**What's left in step 2.**
- Supply management in greedy: muster into an army only what its territory (with train) can feed; march idle starving armies towards space; split or merge armies.
- A useful default for marshal-unaware agents (hahn, wolf, aggressive): an "auto-march" (e.g. the army follows the agent's own blitz choice), or let them start with garrisons only, so comparisons aren't one-sided.
- MCTS: marshal actions are unfiltered in the coarse action set; no army-aware priors beyond greedy's.
- Viewer: army markers (the snapshots are in the logs; events are handled for totals only).
- Learned evaluation: features for armies (fielded units, marshal skills, armies in reach of capitals) and a refit on marshal games.
- Return rule for lost marshals is the minimal one (3 turns, largest territory); capture/ransom and capitals wait for step 5.

### Follow-up: every main agent uses its armies (2026-11-25)

- **greedy supply management:** with marshals and forage, a placement musters only what the territory (with trains) can feed, since garrison attacks use at most 6 units and the rest would starve in an army. Army moves count the train moving with the marshal, so a starving army with nothing in reach marches to fresh territory.
- **`marshal_util`** (our extension of the baseline agents): hahn, wolf and aggressive attack with armies by their own attack rules, march them towards their targets or out of starvation, spend levels by a simple rule, and keep placements within muster and forage room. See `docs/rules-napoleonic.md`.
- **MCTS:** the coarse action set keeps only marches greedy finds useful and greedy's level choice.
- `tools/forage_stats.py` now follows `army_moved` and counts marshals' trains (from the turn_end snapshots); before, its stack and over-limit columns were wrong for marshal runs. The attrition counts were always exact.

Forage on (start_of_turn), twin-seas, gen-1-42 and europe-napoleonic, 30 deals (mixed field: greedy, aggressive, hahn, wolf in every game, 360 games; greedy only: 180 games). Scores are the arena's (turn-limit games by adjudication); "draw" scores turn-limit games as draws among survivors (`tools/rescore.py` on master).

| run | turns | turn limit | army-army / army-garrison / skirmish per game | largest stack | over limit | attrition / combat per game | attrition by agent |
|---|---|---|---|---|---|---|---|
| escalating, marshals off | 72 | 3% | 0 / 0 / 413 | 37.6 | 20% | 481 / 900 | greedy 340, wolf 57, aggressive 60, hahn 25 |
| escalating, marshals on, before | 212 | 19% | 4.8 / 58 / 298 | 30.1 | 26% | 2,643 / 1,264 | greedy 1,893, wolf 314, aggressive 257, hahn 179 |
| escalating, marshals on, **now** | 116 | **0%** | 19.0 / 213 / 256 | 14.7 | 10% | 443 / 1,651 | greedy 137, wolf 104, aggressive 113, hahn 89 |
| fixed, marshals off | 75 | 0% | 0 / 0 / 333 | 14.0 | 8% | 98 / 592 | greedy 29, wolf 8, aggressive 58, hahn 2 |
| fixed, marshals on, before | 193 | 14% | 2.8 / 44 / 319 | 19.5 | 15% | 1,252 / 1,044 | greedy 725, wolf 152, aggressive 177, hahn 199 |
| fixed, marshals on, **now** | 106 | **0%** | 13.2 / 118 / 215 | 11.2 | 4% | 80 / 823 | greedy 28, wolf 11, aggressive 25, hahn 16 |
| greedy only, escalating, marshals off | 78 | 1% | 0 / 0 / 487 | 20.3 | 13% | 365 / 1,351 | |
| greedy only, marshals on, before | 137 | 1% | 21 / 204 / 302 | 15.1 | 11% | 733 / 1,861 | |
| greedy only, marshals on, **now** | 129 | 0% | 20 / 207 / 299 | 14.2 | 10% | 539 / 1,807 | greedy 251, greedy 0.7 288 |

Scores (score / draw score are equal when no game hits the turn limit):

| field | wolf | greedy | aggressive | hahn |
|---|---|---|---|---|
| escalating, marshals off | .566 / .571 | .574 / .569 | .441 / .441 | .419 / .419 |
| escalating, marshals on, before | .398 | **.922** | .393 | .287 |
| escalating, marshals on, now | .595 | .555 | .480 | .370 |
| fixed, marshals off | .589 | .478 | .567 | .367 |
| fixed, marshals on, before | .618 | .672 | .419 | .292 |
| fixed, marshals on, now | .654 | .532 | .454 | .360 |

**Conclusions.**
- **No agent is crippled any more.** With escalating cards the score spread with marshals (.595 to .370) is close to marshals off (.574 to .419), down from greedy at .922 against everyone. With fixed cards wolf gains (.589 to .654) and aggressive loses (.567 to .454): its stack-the-biggest-border placement now has to fit muster and forage room, and armies reward wolf's target continent.
- **Turn-limit games are gone** (0% in every marshal field, from 19% and 14%). Games are still longer than without marshals (116 vs 72 turns, escalating), with about 19 army-against-army and 213 army-against-garrison battles a game.
- **Attrition is back near the marshals-off level** (443 vs 481 a game, escalating; 80 vs 98, fixed). Greedy's own attrition in the mixed field fell from 1,893 to 137 a game; in the greedy-only field from 733 to 539 (still above 365 without marshals).
- Attackers win most army battles (about 90%): armies attack only at their agents' thresholds, and there is no retreat yet (step 3).

**Still left in step 2:** army markers in the viewer; army features for the learned evaluation and a refit on marshal games; MCTS army priors beyond greedy's; a richer rule for lost marshals (capitals, step 5).

### Step 2 finished: viewer armies, army features (2026-11-25)

- **Viewer:** each territory's armies show as a pill in the owner's colour (`⚔12+5`); the tooltip lists units, movement, supply (with train) and wins; marches are filled `⚔→N` arrows in the turn trail, and turn summaries count marches, army attacks, marshals lost and levels spent. Positions follow the events and are checked against every turn_end snapshot in the node tests; unit counts resync from the snapshots. Demo: `viewer/samples/marshals-twin-seas-s3.jsonl`.
- **Army features** in `ai::features` (all 0 without marshals, so existing fits still apply; built-in weights get 0 for them): `army_units_share`, `army_level`, `army_front`, `army_starving`, `marshals_away`. `arena features` loads each turn_end's marshal snapshot, so marshal logs give exact army features.
- **Fit** on 1,800 marshal games (the mixed and greedy-only marshal fields of steps 2 and its follow-up, both card rules, forage on), soft targets, held-out 20% of games:

| features | held-out log loss | accuracy |
|---|---|---|
| uniform | 1.234 | |
| `eval=shares` | 0.913 | 0.648 |
| learned, 25 features (no army features) | 0.810 | 0.681 |
| learned, 30 features (with army features) | **0.804** | **0.685** |

  The army features add a little (0.005). `army_level` carries most of it (weight 0.63, 0.24 × sd: veteran marshals predict winning), then `army_starving` (−0.08 × sd) and `army_units_share` (−0.09 × sd, once army share and the rest are known). Weights: `runs/features-marshals/weights-army.json` (and `weights-noarmy.json`); use with `mcts:eval=learned,eval_file=...`. The built-in weights are unchanged.
- **Not done:** MCTS army priors beyond greedy's (its coarse set already keeps only greedy-useful marches and greedy's level choice).

## TD targets and tree reuse (2026-11-25)

**Data:** `runs/pop-v2.sh` logged 560 games (7 maps, both card rules) with P+v2, P+v2 at 1,000 iterations, Wolf and greedy. They're for the next population refit; not used yet.

**TD(λ) fits** (`fit_eval.py --td-lambda`, 3 rounds of fitted value iteration on the v2 data). TD moves weight towards the current board (border balance, army share, frontier ratio) and away from slow terms (income, region score). Held-out loss against final outcomes is 0.990 for both λ = 0.8 and 0.5, against 0.971 for v2 (expected: TD doesn't fit outcomes directly). Search tests at `rollout_turns=0`, fixed cards, 4 maps, 2 vs 2:

| match | score (TD side) |
|---|---|
| TD λ = 0.8 vs v2 (320 games) | 0.496 ± .015 |
| TD λ = 0.5 vs v2 (320 games) | 0.493 ± .015 |
| TD λ = 0.8 vs Wolf (160 games) | 0.513 ± .021 (v2 scored 0.520) |

**No gain from TD.** With snapshots every 4 player-turns and outcome-fitted features, bootstrapping doesn't help the search; the weights were also still moving after 3 rounds.

**Tree reuse** (`reuse_tree=true`, 320 games, P+v2 with vs without): **0.500 ± .015, no gain**, despite about 1.8× the visits per decision. The likely cause is open loop: a reused subtree's statistics average over dice outcomes the real game has now resolved (after a blitz, the child's subtree mixes the won and lost branches), so the carried-over visits mislead about as much as they help. Options: reuse only after deterministic moves (placements, end-attack), or decay the reused visits. It stays off by default.

**Where that leaves the solver:** 4× iterations help (0.595), but reusing biased open-loop visits doesn't, and both evaluation upgrades (v2 features, TD) only pay without rollouts. The open-loop design itself may be the next limit: explicit chance nodes (bucketed blitz outcomes) would make reuse valid and let decisions depend on how battles went. Macro-actions to reach the next round are the other lever.

## Naval heuristics: sea-aware security, projection, fleet jobs, archipelago (2026-11-25)

Design and full tables are in `docs/rules-naval.md` ("Sea-aware heuristics").

**Added:**
- `ai::sea`: amphibious threat to a coast (enemy loaded transports in reach, plus ready empties at half weight, discounted by our fleet cover via fleet odds), sea control, projection, and `chain_clear`: exact odds for fleets attacking one after another, which is the only way the engine lets a stack attack.
- Greedy, behind `sea_terms`:
  - amphibious threat in placement pressure and fortify, with threatened coasts counting as fronts;
  - a projection value for loaded transports;
  - fleet jobs: piecemeal attacks, hunting, holding seas next to our coasts, and an exposure cost;
  - two commitment fixes that ended ships shuttling between seas.
- Three learned-eval features (`sea_threat`, `sea_control`, `sea_projection`; weight 0 until a naval refit).
- An archipelago generator (`arena mapgen --archipelago`) with `maps/archipelago-8x5-1.json`, and a `deal_regions` setup mode.
- A `proj/turn` column in `tools/naval_stats.py`.
- A viewer demo, and viewer tests that check each sample against its own map.

**Results:**
- Twin-seas-naval:
  - Sea battles 0 → 127 per 80 games.
  - New beats old greedy 0.533 ± .029.
  - Against `naval=false`, wolf and hahn it's within noise of the old play, but wins more decisive games against wolf (24 vs 11).
  - The turn-limit rate stays high: 56–73 of 80 games.
- Archipelago:
  - Every game in every matchup hits the turn limit.
  - New greedy defends well (it sinks old greedy's invasions: 1,411 armies lost at sea against 327), but nobody takes islands.
  - Sea power doesn't decide games with one-turn planners. The next step is multi-turn invasion operations.

## Napoleonic step 3: battles, first version (2026-11-25)

Rules as implemented: `docs/rules-napoleonic.md`, "Battles: implemented (step 3)". Army battles are fought in rounds of 3 rolls with the attacker deciding to continue or retreat after each; neighbouring armies join both sides; a retreat costs a free round plus pursuit dice for a quarter of the winner's army units; defenders withdraw by a standing rule below 20% chance of holding; destroyed armies' marshals are killed (1–2 on a d6) or captured.

Mixed field (greedy, aggressive, hahn, wolf in every game), forage and marshals on (start_of_turn attrition), twin-seas, gen-1-42 and europe-napoleonic, 30 deals (360 games) per row. "Battles off" is step 2 (it reproduces the step-2 follow-up numbers exactly, so the master merge didn't change marshal games). Combat losses count battle rounds, joined armies' losses and retreat losses (not attrition).

| run | turns | turn limit | army-army / army-garrison / skirmish per game | attacker wins: army-army, army-garrison | retreats per game (attacker / defender) | retreat losses (of which pursuit dice) | joined armies' share of losses | marshals lost per game (killed / captured) | largest stack |
|---|---|---|---|---|---|---|---|---|---|
| escalating, battles off | 116 | 0% | 19.0 / 213 / 256 | 91%, 88% | - | - | - | 49.2 | 14.7 |
| escalating, battles on | 118 | 1% | 35.0 / 117 / 269 | **57%**, 86% | 11.8 / 9.8 | 5.5% (2.1%) | 11.4% | 38.8 (6.3 / 12.5) | 28.6 |
| fixed, battles off | 106 | 0% | 13.2 / 118 / 215 | 92%, 86% | - | - | - | 49.7 | 11.2 |
| fixed, battles on | 101 | 0% | 19.0 / 85 / 217 | **68%**, 86% | 2.5 / 1.6 | 1.1% (0.4%) | 3.8% | 44.5 (5.9 / 12.1) | 13.5 |

Scores (score / draw score / decisive; equal where no game hits the turn limit):

| field | greedy | wolf | aggressive | hahn |
|---|---|---|---|---|
| escalating, battles off | .555 | .595 | .480 | .370 |
| escalating, battles on | .604 / .602 / .600 | .589 | .454 | .354 |
| fixed, battles off | .532 | .654 | .454 | .360 |
| fixed, battles on | .540 | .659 | .444 | .356 |

**What it shows.**
- **Army battles became real contests.** The attacker now wins 57% (escalating) and 68% (fixed) of army-against-army battles, down from about 91%, because defenders get joined by neighbouring armies and attackers retreat when the odds turn. Army-against-army battles are more frequent (35 vs 19 a game, escalating), since a battle that pulls in a neighbouring army counts as army against army.
- **Retreats are common but cheap.** About 12 attacker and 10 defender retreats a game with escalating cards. Retreating sides lose 5.5% of all combat losses (2.1% to pursuit dice): a retreat usually saves the army. Marshals are lost less often (39 vs 49 a game), about a third of them killed.
- **No agent is crippled, and the balance barely moves.** The score spread is close to step 2; greedy gains a little with escalating cards (.555 to .604).
- **Games stay decisive** (1% turn limit with escalating cards, 0% fixed) at about the same length.
- **A side effect to fix:** greedy's attrition rose with escalating cards (137 to 368 armies a game) and the largest stack doubled (14.7 to 28.6). When a battle is won every joined army moves into the conquered territory, so a victory piles several armies on one territory that can't feed them; greedy then has to march them apart. The fix is a rules or policy change: joined armies stay home (only the lead army advances), or advance only as far as forage allows.

**Left in step 3:** the joined-army advance above; agents choosing whether armies join (now automatic); battle odds that account for retreat policies (the agents use fight-to-the-end odds); pursuit from cavalry once unit types exist (step 4).

## Naval invasion plans for greedy (2026-11-26)

Design, leaks found and fixed, and the full tables are in `docs/rules-naval.md` ("Invasion plans").

**Added:** `ai::greedy_invasion`, a plan greedy keeps between turns (target region, staging sea), behind `greedy:invasions` (default on).
- It sizes the force with an exact chain-landing model (transport-sized assaults, P(win) and expected beachhead), against the defender's response and a counter-attack.
- Reinforcements go to armies at the port first, then the escort, then transports last. Armies are fortified to the port.
- It loads only when next turn's landing meets the standard, then sails and lands in the same turn. A force that can't land retreats onto the port rather than being left at sea.
- With `inv_exclusive` (default), plans are the only invasions.

**Results** (160 games per pairing):
- Archipelago:
  - Islands taken in self-play: 80 vs 4 per 80 games.
  - Against wolf: 0.814 vs 0.287 (territories 16 vs 4 a seat). Against hahn: 0.428 vs 0.192.
  - New vs old: 0.394 placement, but 10.21 vs 9.79 territories a seat and a level draw score (ties at the turn limit go by armies, which ships cost).
  - Armies lost at sea in self-play: 255 vs 2,500.
  - Still 100% turn limit: conquests stop after ~25 rounds, when stacks outgrow any muster.
- Twin-seas-naval:
  - Head-to-head tie (0.500).
  - Self-play turn limit 63/80 vs 73/80.
  - Worse against wolf (0.452 vs 0.495), where quick single landings did better and plans retreat a lot.

### Step 3 follow-up: only the lead army advances (2026-11-26)

When an army attack wins, only the lead army now moves in (the largest surviving attacker if the lead fell, so the territory is never left empty); joined armies stay home, or under forage follow only if the conquered territory can feed them with their trains. Same mixed field, maps and seeds as the step-3 table (360 games per row; forage, marshals and battles on).

| run | turns | turn limit | greedy attrition / game | all attrition / game | largest stack (marshal_stats) | army-army attacker wins | retreats (att / def) | scores: wolf, greedy, aggressive, hahn |
|---|---|---|---|---|---|---|---|---|
| escalating, all joined armies advance (before) | 118 | 1% | 368 | 688 | 28.6 | 57% | 11.8 / 9.8 | .589, .604, .454, .354 |
| escalating, lead advances (now) | **95** | 0% | **101** | **331** | **14.4** | 68% | 7.2 / 9.5 | .584, .547, .474, .394 |
| fixed, before | 101 | 0% | 35 | 92 | 13.5 | 68% | 2.5 / 1.6 | .659, .540, .444, .356 |
| fixed, now | 97 | 0% | 27 | 77 | 11.4 | 70% | 2.1 / 1.5 | .646, .532, .451, .370 |

(Draw and decisive scores equal the scores: no game hit the turn limit.) Greedy's attrition is back near step 2's 137 a game and the largest stack back to step 2's 14.7; games are shorter (95 turns). Greedy's escalating-card score returns from .604 to step 2's level (.547): part of its gain came from stacking conquered territories. Attackers win army battles a little more often (68%), since fewer armies are left exposed on a starving conquered territory to be counter-attacked.

**Retreat-aware odds** (`crates/ai/src/retreat_odds.rs`): a DP over (attackers, defenders) at round boundaries, for a retreat threshold, gives P(win) and expected attacker losses including the free round and pursuit of a retreat (a test checks it equals fight-to-the-end odds with no retreat and saves units in battles the attacker usually loses). `greedy:retreat_odds=true` scores army attacks with it, counting the armies that join each side. Head to head against plain greedy (180 games per card rule, same maps, forage, marshals and battles on):

| | greedy with retreat odds | plain greedy | attrition per game (with / plain) |
|---|---|---|---|
| escalating | .498 | .502 | 287 / 179 |
| fixed | .508 | .492 | 35 / 33 |

Neutral in score (both within ±0.02) and worse in attrition with escalating cards: counting joined attackers makes more attacks look feasible, and since only the lead advances, the joined armies are left on the borders they massed on. So it is off by default; the mixed-field numbers above are with it off. Agents choosing which armies join (task 3) was not done; joining stays automatic.

### Step 3: joining by choice, with marching reach (2026-11-26)

Joining is no longer automatic: the attacker commits armies within marching reach in a `join` phase (`join_battle`, then `continue_battle`), and the defender's armies within reach join by a standing rule (largest first, while its chance of holding is below 0.6). Reach is marching reach, through own territory: the attacker's marches left this turn, the defender's movement skill (before, only armies adjacent to the target joined, and all of them). Agents' joining rules: greedy joins while P(win) < 0.9 if the army raises it by at least 0.05 (`join_enough`, `join_gain`); wolf the same at 0.8 / 0.03; aggressive commits everything; hahn High Chance joins until it outnumbers the defenders, Full Force and Random commit everything.

Same mixed field, maps and seeds as before (360 games per row; forage, marshals and battles on; scores are score / draw / decisive, equal unless noted):

| run | turns | turn limit | army-army / army-garrison / skirmish per game | attacker wins army-army | joins per game (attacker / defender) | retreats (att / def) | greedy attrition | scores: wolf, greedy, aggressive, hahn |
|---|---|---|---|---|---|---|---|---|
| escalating, automatic adjacent joining | 95 | 0% | 33.8 / 117 / 220 | 68% | (all adjacent) | 7.2 / 9.5 | 101 | .584, .547, .474, .394 |
| escalating, joining by choice | 94 | 0% | 40.1 / 92 / 218 | 64% | 15.7 / 39.8 | 10.1 / 10.8 | 112 | .628, .543, .438, .392 |
| fixed, automatic | 97 | 0% | 18.4 / 83 / 209 | 70% | (all adjacent) | 2.1 / 1.5 | 27 | .646, .532, .451, .370 |
| fixed, by choice | 93 | 0% | 19.3 / 74 / 202 | 65% | 6.6 / 13.1 | 2.5 / 1.5 | 28 | .629, .569 / .570, .435, .367 |

- Defenders join far more often than attackers (40 vs 16 a game): the defender's reach is its full movement skill (armies inland can reach the front), the attacker's only the marches left this turn, and agents decline joins that don't add enough. Joined armies bring about 10 units (escalating). Attackers win a little less (64%), and army battles are more common (40 a game).
- Wolf gains with escalating cards (.584 to .628) and aggressive loses (.474 to .438): committing everything exposes aggressive's home territories. Games stay decisive (0% turn limit with escalating, 1 game in 360 with fixed).

**Retreat-odds A/B again** (greedy against `greedy:retreat_odds=true`, which now counts the attacker armies within reach and the defender's standing rule through `GameState::preview_battle`; 180 games per card rule):

| cards | retreat odds | plain | turn limit | attrition (retreat odds / plain) |
|---|---|---|---|---|
| escalating | **.537** / .538 / .533 | .463 | 7% | 614 / 429 |
| fixed | .479 | **.521** | 1% | 28 / 83 |

With joining by choice the result depends on the card rule: retreat-aware odds win with escalating cards (+0.074, about 2.6 standard errors) and lose with fixed cards (−0.042, about 1.5 SE). It stays off by default; worth a per-card-rule default or a larger run before switching.


## Compressed run logs (2026-11-26)

Run logs older than an hour were gzipped in place (`pigz`), which took the runs folders from about 35 GB to 6 GB. Everything that reads logs accepts `.jsonl.gz`: the viewer (by gzip magic bytes, via `DecompressionStream`), `arena features` (directories are searched for `*.jsonl` and `*.jsonl.gz`), tournament `--resume` (a log gzipped after it finished still counts), and the Python stats tools (`tools/logio.py`). To compress new runs: `find runs/x -name '*.jsonl' -print0 | xargs -0 pigz`.

## Naval invasion follow-up waves (2026-11-27)

Details and full tables are in `docs/rules-naval.md` ("Follow-up waves").

**Added:**
- `greedy:inv_waves` (default off) with `inv_safety` (1.0). After a landing, the plan places reinforcements on our weakest territory on the island and ferries spare port armies over; the escort clears a blocked ferry sea when the odds allow. It stops once every territory of ours there is safe: armies / (land + amphibious threat + the neighbours' next reinforcements + 1) ≥ `inv_safety`.
- `tools/island_stats.py`: islands taken and held, beachheads, seats eliminated and turn-limit rate per agent, from logs.

**Why the WIP waves phase never ran:** it ended when the landing sea held enemy fleets, which it almost always does after a landing. Placing on the beachhead needs no ship. A further 6 of 15 beachheads fall on the defender's next turn, before any wave.

**Results** (160 games per pairing):
- Archipelago, all games at the turn limit: on vs off 0.499. Against old 0.418 (off 0.430), wolf 0.797 (0.796), hahn 0.505 (0.459). Islands held go up by 10–20%: 138 vs 124 against old, 198 vs 167 against hahn.
- Twin-seas-naval: neutral everywhere (on vs off 0.501; turn-limit rates the same).
- **The stalemate is economic, not tactical.** Rule experiments (waves vs old): bigger transports (6 or 10) give plans 13.5–14 territories a seat against 6–6.5, but every game still hits the turn limit. Fixed cards change nothing. Only upkeep together with bigger transports ends games: upkeep income − ⌊armies/10⌋ + fixed cards + capacity 6 gives 26 of 160 decisive, all won by the invader. Upkeep was a throwaway hack, reverted; no default rules were changed.

## Naval: cheap transports, upkeep, beachhead hold, asymmetric maps (2026-11-27)

Details and tables are in `docs/rules-naval.md` ("Cheaper transports, upkeep, beachhead hold, asymmetric maps").

**Rules:**
- Transports cost 1 (the naval default; was 2).
- `upkeep` is a rule option (0 = off): income − ⌊armies / upkeep⌋, at least 1.
- No golden or sample logs changed; three engine naval tests had their pools adjusted.

**Cheap transports help the plans:**
- Archipelago 0.546 vs 0.430 against `invasions=false` (islands held 204 vs 124).
- Twin-seas 0.523 vs 0.506, with more decisive games (46 vs 31).
- Twice as many transports are built, but they are used (about one load each), so the build logic wasn't re-tuned.

**Beachhead hold:** `inv_hold` 1.5–2, or the new `inv_hold_all` (all adjacent stacks + amphibious threat), raises beachheads kept to the next turn from 57% to 67–70%. But plans land less, so islands held and score don't improve. The defaults are unchanged.

**Maps** (`tools/mapbuild/naval_maps.py`): `mainland-islands`, `world-naval`, `inland-sea` and `europe-naval` (Britain cut off by sea; real shapes in the viewer).

**Results** (160 games per pairing, random deal):
- Waves make no difference anywhere.
- Plans do best where the sea separates real prizes:
  - world-naval: 0.553 against old with upkeep; 8.2 vs 1.6 overseas territories against wolf.
  - mainland-islands: 0.575 against wolf.
- Europe-naval: greedy loses to hahn (0.38), and also loses on the plain Europe map, so it's greedy's land play there.
- Upkeep 10 makes these maps slower, not more decisive.

## Napoleonic step 4: unit types (2026-11-27)

Unit types as in `docs/rules-napoleonic.md` ("Unit types: implemented (step 4)"): infantry, cavalry and artillery; Shogun-style phased combat (opening salvo by both sides' artillery, then a ranged and a melee phase each round); pursuit from cavalry only; `raise` for cavalry and artillery (which fill the armies' rows first); typed occupy and fortify. Greedy raises a 6-point bundle of guns or horse for an army near an enemy when its simulated attack odds beat 6 infantry by 0.02; hahn, wolf and aggressive place infantry only. Same mixed field, maps and seeds as step 3 (greedy, aggressive, hahn, wolf; twin-seas, gen-1-42, europe-napoleonic; 30 deals, seed 17; forage, marshals and battles on; 360 games per row). Scripts: `runs/units.sh`; unit columns from `tools/unit_stats.py`, battle columns from `tools/marshal_stats.py`.

**Scores** (score = draw = decisive unless noted; ±0.02):

| run | turns | turn limit | greedy | aggressive | wolf | hahn |
|---|---|---|---|---|---|---|
| escalating, no unit types (step 3) | 94 | 0% | .543 | .438 | .628 | .392 |
| escalating, cavalry 2 | 89 | 0% | **.681** | .539 | .454 | .327 |
| escalating, cavalry 3 | 91 | 1% | **.681** | .529 | .450 | .341 |
| fixed, no unit types (step 3) | 93 | 0% | .569 | .435 | .629 | .367 |
| fixed, cavalry 2 | 98 | 0% | **.607** | .551 | .488 | .354 |
| fixed, cavalry 3 | 99 | 0% | **.618** | .540 | .488 | .355 |

**What greedy buys and fields** (per game; the others buy no cavalry or artillery):

| run | points: infantry / cavalry / artillery | cavalry share of points | artillery share of points | cavalry / artillery raised | cavalry share of army units | artillery share of army units | pursuit hits by greedy |
|---|---|---|---|---|---|---|---|
| escalating, cavalry 2 | 459 / 6.3 / 39.7 | 1.2% | 7.9% | 3.1 / 19.8 | 4.9% | 24.4% | 1.74 |
| escalating, cavalry 3 | 496 / 5.1 / 39.6 | 0.9% | 7.3% | 1.7 / 19.8 | 3.2% | 24.1% | 1.04 |
| fixed, cavalry 2 | 235 / 2.6 / 27.7 | 1.0% | 10.5% | 1.3 / 13.9 | 5.0% | 34.0% | 0.31 |
| fixed, cavalry 3 | 234 / 2.0 / 28.6 | 0.8% | 10.8% | 0.7 / 14.3 | 2.1% | 35.8% | 0.11 |

**Battles** (per game):

| run | army-army (attacker wins) | skirmishes (attacker wins) | joins att / def | retreats att / def | combat losses | retreating share (pursuit) |
|---|---|---|---|---|---|---|
| escalating, step 3 | 40.1 (64%) | 218 (79%) | 15.7 / 39.8 | 10.1 / 10.8 | 1,273 | 4.6% (1.2%) |
| escalating, cavalry 2 | 35.1 (53%) | 204 (73%) | 14.5 / 29.6 | 15.0 / 6.2 | 1,127 | 5.2% (0.2%) |
| escalating, cavalry 3 | 35.1 (53%) | 204 (73%) | 14.3 / 29.7 | 14.9 / 6.2 | 1,130 | 5.1% (0.1%) |
| fixed, step 3 | 19.3 (65%) | 202 (79%) | 6.6 / 13.1 | 2.5 / 1.5 | 728 | 1.0% (0.3%) |
| fixed, cavalry 2 | 24.7 (58%) | 195 (73%) | 10.0 / 16.2 | 8.9 / 2.8 | 741 | 2.1% (0.0%) |
| fixed, cavalry 3 | 24.8 (58%) | 196 (73%) | 9.9 / 16.3 | 8.9 / 2.9 | 742 | 2.1% (0.0%) |

**Greedy against infantry-only greedy** (`greedy:raise=false`, which still uses the typed odds; 180 games per row, two of each in every game):

| cards | cavalry 2 | cavalry 3 |
|---|---|---|
| escalating | **.575** / .425 | **.582** / .418 |
| fixed | **.565** / .435 | **.565** / .435 |

- **Greedy buys artillery, almost no cavalry.** About 8-11% of its points go on guns (a quarter to a third of its army units), about 1% on horse. Artillery wins the comparison because it fires in the salvo and every ranged phase, before melee, and supports an infantry; cavalry's attack of 3 doesn't match that at the same price, and pursuit is not in greedy's estimate. Cavalry is mostly bought once an army's gun row is full. At cost 3 greedy raises about half as much cavalry (3.1 to 1.7 a game, escalating) and its pursuit hits fall from 1.7 to 1.0 a game; nothing else moves.
- **Pursuit is now a small effect:** 0.1-0.2% of combat losses come from pursuit dice (1.2% with the step-3 stand-in), since only greedy has cavalry. Retreats still cost the free round.
- **Types help greedy a lot:** +0.14 (escalating) and +0.04/+0.05 (fixed) in the mixed field, and +0.15/+0.13 head to head against infantry-only greedy. Part of the mixed-field gain also comes from the typed odds (all opponents keep count-based odds and Risk-table rules, which misjudge typed battles). Wolf drops most (.628 to .454 with escalating cards).
- **Attackers win fewer army battles** (64% to 53%, escalating) and retreat more (10 to 15 a game): defence 2 for every type against attack 1 for unsupported infantry makes defending stronger than in Risk dice, and the defender now retreats less (6 vs 11).
- **Cavalry cost 2 vs 3 makes no difference to scores** (all within 0.01), because cavalry barely matters to how the agents play.

### Unit types: balance (2026-11-27)

Changes after step 4 (`docs/rules-napoleonic.md`, "Unit types: implemented"): **artillery costs 3** (cavalry 2); greedy's raise comparison counts its cavalry's value in retreats (pursuit, and the screen when on; `greedy:raise_retreat`, 0.3); **hahn, wolf and aggressive use the typed estimate** for attacks, blitzes, joins and retreats (still infantry only); two balance levers as rules parameters, **(a) pursuit** `pursuit_dice` x `pursuit_value` and **(b) cavalry screen** `cavalry_screen` (each retreating cavalry cancels a retreat hit on that value or less). Same field, maps and seeds as step 4 (360 games per row; greedy vs `greedy:raise=false` two seats each). Scripts: `runs/units2.sh` (one row), `runs/units2-grid.sh`, `runs/units2-ab.sh`, `runs/units2-final.sh`, `runs/units2-fixed.sh`; rows from `tools/unit_rows.py` (which reads `tools/unit_stats.py` and `tools/marshal_stats.py` output). Shares are greedy's (the others buy infantry only); "pursuit %" is the share of all combat losses from pursuit dice.

**Lever grid** (escalating cards, mixed field; cavalry 2, artillery 3; ±0.02):

| pursuit | screen | greedy | aggr | wolf | hahn | points inf/cav/art % | army units inf/cav/art % | greedy pursuit hits/game | retreating % of losses (pursuit %) | turn limit |
|---|---|---|---|---|---|---|---|---|---|---|
| 1 die at 3 | off | .544 | .589 | .512 | .355 | 90/6.8/3.1 | 73/20/7 | 8.1 | 7.8 (0.7) | 2% |
| 1 die at 3 | 3 | .556 | .559 | .519 | .366 | 91/6.5/2.7 | 67/25/8 | 9.4 | 7.5 (0.7) | 2% |
| 1 die at 3 | 6 | .581 | .544 | .531 | .344 | 90/7.0/2.5 | 67/26/7 | 9.7 | 7.3 (0.8) | 1% |
| **2 dice at 3** | **off** | **.597** | .540 | .498 | .365 | 90/6.6/2.9 | **67/25/8** | 18.2 | 8.2 (1.5) | 1% |
| 2 dice at 3 | 3 | .549 | .532 | .545 | .373 | 90/7.5/2.1 | 65/28/7 | 16.6 | 7.6 (1.4) | 3% |
| 2 dice at 3 | 6 | .594 | .523 | .533 | .349 | 90/8.0/2.5 | 67/26/6 | 18.3 | 7.5 (1.5) | 1% |
| 2 dice at 4 | off | .553 | .531 | .553 | .364 | 88/8.8/2.9 | 66/26/8 | 19.4 | 8.1 (1.5) | 2% |
| 2 dice at 4 | 3 | .521 | .549 | .549 | .381 | 87/10.1/2.4 | 65/29/6 | 19.4 | 7.7 (1.6) | 1% |
| 2 dice at 4 | 6 | .551 | .534 | .535 | .380 | 88/9.2/2.6 | 64/30/6 | 22.4 | 7.7 (1.8) | 1% |

**Greedy against infantry-only greedy** (escalating):

| pursuit | screen | greedy / inf-only | army units inf/cav/art % | pursuit % of losses | attacker retreats / defender retreats |
|---|---|---|---|---|---|
| 1 die at 3 | off | .491 / **.509** | 73/21/6 | 1.2 | 17.7 / 8.2 |
| 1 die at 3 | 6 | .515 / .485 | 68/26/6 | 1.5 | 17.4 / 7.8 |
| **2 dice at 3** | **off** | **.552** / .448 | 69/24/7 | 2.4 | 17.1 / 8.1 |
| 2 dice at 3 | 6 | .536 / .464 | 67/27/6 | 2.7 | 17.1 / 7.9 |

**Checks** (escalating, mixed, one pursuit die): artillery at cost 2 again: greedy .642, buys 9% cavalry and 24% artillery (army units), as in step 4; greedy without the retreat term (`raise_retreat=0`): .542, 15% cavalry, 7% artillery.

**Chosen defaults: cavalry 2, artillery 3, pursuit 2 dice at 3, no screen.** Both card rules (360 games per row):

| cards | field | turns | turn limit | scores | points inf/cav/art % | army units inf/cav/art % | greedy pursuit hits/game | army-army battles (attacker wins) | retreats att / def | combat losses | retreating % (pursuit %) |
|---|---|---|---|---|---|---|---|---|---|---|---|
| escalating | mixed | 108 | 1% | greedy **.597**, aggr .540, wolf .498, hahn .365 | 90/6.6/2.9 | 67/25/8 | 18.2 | 44.2 (51%) | 21.2 / 8.9 | 1,249 | 8.2 (1.5) |
| escalating | infantry-only greedy in the mixed field | 110 | 1% | greedy .493, aggr .622, wolf .531, hahn .355 | - | - | 0 | 46.0 (49%) | 23.6 / 9.5 | 1,322 | 7.5 (0.0) |
| fixed | mixed | 108 | 0% | greedy .438, aggr .580, wolf **.623**, hahn .359 | 88/10.9/1.4 | 67/30/3 | 2.2 | 28.5 (56%) | 12.7 / 4.0 | 788 | 3.0 (0.3) |
| fixed | infantry-only greedy in the mixed field | 108 | 0% | greedy .437, aggr .564, wolf .656, hahn .344 | - | - | 0 | 28.1 (54%) | 14.1 / 3.9 | 818 | 2.9 (0.0) |
| escalating | greedy vs inf-only | 99 | 1% | **.552** / .448 | 89/7.4/3.1 | 69/24/7 | 14.5 | 36.6 (55%) | 17.1 / 8.1 | 1,229 | 7.1 (2.4) |
| fixed | greedy vs inf-only | 105 | 1% | .499 / .501 | 87/11.9/1.5 | 59/38/3 | 1.4 | 19.7 (59%) | 10.4 / 2.2 | 764 | 1.5 (0.4) |

- **Artillery at 3 stops dominating.** At cost 2 greedy put 24% of its army units in guns; at 3 it's 7-8% (escalating) and 3% (fixed).
- **Cavalry is now bought.** At cost 2 with the retreat term, greedy fields 20% cavalry with one pursuit die, 25% with two (escalating; 30% with fixed cards). The retreat term adds about 5 points of share (15% without it).
- **Only two pursuit dice make the mix pay.** With one die, greedy that raises loses to infantry-only greedy (.491); with two it wins .552 (escalating). The screen (lever b) adds a little cavalry and nothing to the score (.515 with one die, .536 with two), so it stays a parameter, off. Two dice at 4 push cavalry to 26-30% with no gain.
- **Pursuit matters but doesn't decide:** 1.5% of all combat losses in the mixed field (only greedy has cavalry), 2.4% head to head, about 18 hits a game for greedy (escalating); retreats overall take 7-8% of losses. With fixed cards there are fewer, smaller battles and pursuit is 0.3%.
- **Typed odds make the baselines much stronger,** so greedy's mixed-field lead from step 4 was mostly their misjudged battles: escalating, greedy .681 (step 4) to .597; fixed, .607 to .438, with wolf .623. Infantry-only greedy scores the same as raising greedy with fixed cards (.437 / .438), so with fixed cards the types neither help nor hurt it; greedy's weakness there is elsewhere (its attack and army choices against typed-odds opponents).
- **Battles:** attackers win about half the army battles (51% escalating, 56% fixed) and retreat 2-3 times as often as defenders. Turn-limit games stay at 0-3%. Games are longer than in step 4 (108 vs 89-99 turns), because the opponents no longer throw armies into typed battles they misjudge.

## Attitudes, personalities and difficulty (2026-11-27, branch `attitudes`)

Full design, parameters and tables: docs/attitudes.md. Each AI keeps βᵢⱼ toward every other player and plays for `uᵢ = pᵢ + Σ β'ᵢⱼ pⱼ` (p from the learned evaluation). Harm and help are measured as changes in P(win) across each combat action. β' adds a near-win fade, "friendship ends with two players left", and a leader term. MCTS backs up utilities using every player's public attitudes; greedy, wolf and hahn scale attack values. Off by default: the golden logs of every agent kind are unchanged.

- **Fun** (paired seeds, 4 maps, both card rules): lead changes +30–100%, comebacks +9–13 points, round-5-leader wins −5–14 points. This holds in heuristic fields (800 games per rule), mixed fields with MCTS (192) and MCTS-only fields (192, escalating cards). Feuds form (about 2–3 per game); alliances are rare and don't stall games. Under fixed cards the heuristic games get longer (22 → 35 rounds).
- **Tuning:** the leader term causes most of the fun gain and the extra length (`att_leader=0` is close to off). Reciprocity sets the feuds and alliances (`att_khelp=4` gives about 1 alliance a game). The neutral defaults are kept.
- **Strength:** 2 vs 2 on vs off: greedy .540 / .527, wolf .516 / .509, P .524 / .493 (esc / fixed; within noise for P). No loss.
- **Personalities:** all seven within ±0.06 of each other, with no consistent order.
- **Difficulty**, calibrated with a greedy stand-in (`greedy:human=LEVEL`) against 3 heuristic AIs: Easy .60, Normal .26, Hard .11 wins (the stand-in gets .18 with no attitudes). Against a field with MCTS, Easy only lifts it from .03 / .01 to .08 / .34 (esc / fixed).
- **Found:** greedy never attacks with stacks above about 100 armies (`BattleOdds::expected_survivors` clamps at 80). This is the main cause of escalating-card turn limits among heuristic agents. It is not fixed here because the fix changes the baselines.

## Merge and cleanup (2026-11-27)

Merged `human-naval`, `naval-heuristics`, `napoleonic` and `attitudes` into master; all worktrees removed and the merged branches deleted. Each worktree's `runs/` folder (git-ignored results) moved to `runs/worktrees/<name>/`, so paths quoted in the sections above as `runs/x` from those branches are now `runs/worktrees/<branch>/x` (e.g. attitudes' `runs/att/` is `runs/worktrees/attitudes/att/`). All logs there are gzipped.

## Difficulty levels, fixed cards as standard, greedy's big stacks (2026-11-27, branch `difficulty`)

### Greedy's big-stack bug

`BattleOdds::expected_survivors` clamped both sides to the 80-army table, so a blitz with more than about 100 armies was charged nearly all its armies as losses and greedy never made it. Measured first on the clamped build (`runs/diff/bug-old-*`, fixed cards, the four usual maps; `runs/diff/stacks.py` rebuilds the board from the logs):

| field (fixed cards) | games | games with a stack > 81 | median / p90 / max largest stack | greedy attack decisions with a clamped candidate |
|---|---|---|---|---|
| greedy vs wolf (2 + 2) | 800 | 4.5% | 39 / 71 / 11,716 | 0.82% |
| greedy only | 800 | 7.0% | 39 / 72 / 11,458 | 0.99% |
| greedy ×2, wolf, P | 192 | 2.6% | 39 / 68 / 9,166 | 0.57% |

Big stacks are rare, as expected, but where they occur they stall the game: the 11,000-army stacks are turn-limit games, which are exactly the games where the clamp kept greedy from attacking.

**Fix:** beyond the table, when the other side fits in half the table, the battle is the table's `max` battle with the extra armies added to the big side (exact while the big side keeps rolling its full dice); otherwise both sides are scaled down as `p_win` already did, and the survivors scaled back up. A test checks a 40-army table against a 240-army one within 10% of the losses. `p_win` is unchanged.

Effect, paired seeds, clamped → fixed:

| field | cards | games | outcome changed | turn-limit games |
|---|---|---|---|---|
| greedy vs wolf | fixed | 800 | 0.6% | 5 → 0 |
| greedy only | fixed | 800 | 3.3% | 26 → 0 |
| greedy ×2, wolf, P | fixed | 192 | 1.0% | 1 → 0 |
| greedy vs wolf | escalating | 800 | 22.5% | 57 → 18 |
| greedy only | escalating | 800 | 59.5% | 462 → 162 (58% → 20%) |

Scores barely move (greedy vs wolf .428 → .429; P .936 → .936). Under fixed cards the fix removes every turn-limit game in these fields. No golden log changed (no battle in the golden games goes beyond the table). Wolf, the naval invasion planner and retreat odds also call `expected_survivors`, so they get the same correction.

### Difficulty: four levels, MCTS mercy, fixed-card calibration

Details and tables: docs/attitudes.md ("Difficulty" and "Calibration with fixed cards").

- **Levels:** Easy, Normal (the default), Hard, Expert. **Hard is unbiased**: each AI treats a human exactly as another AI, with its own personality. **Expert** is the old Hard (rest −0.15, [−0.4, −0.05], leader × 1.5). Easy is now rest 0.3, [0.15, 0.6], leader × 0.5; Normal rest 0, [−0.3, 0.3], leader × 0.6 (both slower to trust, quicker to blame).
- **MCTS mercy:** the utility term can't make MCTS spare a human (in the final duel `pᵢ + w·pⱼ` ranks moves as pᵢ does for any w < 1; scaling β ×10 for MCTS moved Easy from .10 to .13). Biased levels add a root term instead: root actions attacking the human are credited `mercy · max(0, 1 − p_h/0.9) · (1 − pᵢ) · max(0, 1 + β − leader·L_h)` less (Easy 0.5, Normal 0.9, Hard and Expert 0). The (1 − pᵢ) factor lets a dominant AI finish: a constant penalty sent 64% of games to the turn limit.
- **Calibration** (greedy stand-in as human, fixed cards; H = greedy, wolf, greedy heuristic AIs, 800 games; M = P, greedy, wolf, 384 games): Easy .627 / .641, Normal .246 / .247, Hard .145 / .031, Expert .062 / .005 (no attitudes: .179 / .005). Open: a wolf-heavy field (H2) gives much weaker levels (Easy .26, Normal .11, Hard .14).

### Fixed cards as the standard rules

`RulesConfig::standard()` (the defaults with fixed cards) is what the arena (`play`, `tournament`) and the play server use when no rules are given, and `RulesConfig::from_json_standard` fills any partial rules JSON from it, so a JSON without `card_bonus` means fixed cards. The play form defaults to Fixed. `RulesConfig::default()` stays escalating: changing it would silently reinterpret every stored `--rules '{}'`, rules block and map ruleset written so far (serde fills missing fields from `Default`), and would need the golden logs and many engine tests pinned to escalating; keeping the engine default and switching the setup layer touches three call sites and no golden. `arena bench` and the arena's position sampler keep the engine default, so throughput numbers stay comparable.

### Standard field

greedy, wolf and P (see "Standard analysis setup" at the top). hahn, aggressive, passive and random stay for tests and occasional reference. No tracked script defined a default field (the tournament scripts live in the untracked `runs/`); the README example now uses the standard setup.
## Greedy on Europe, and the Europe design (2026-11-27, branch `europe`)

The design for the thematic Europe game (seven nations, 1805 starts, neutrals, sea-zone trade income, the `napoleonic-europe` preset, victory cities, a phased plan) is in `docs/europe.md`, updated with the user's decisions of 2026-11-28 (recorded in `plan.md` on master). The scenario phases haven't started.

**Greedy's weakness, with fixed cards.** Setup: 2 greedy against 2 of the opponent, 4 players, random deal, fixed cards, 60 deals = 120 games per cell (±0.025), seed 5. "Plain" = Risk rules; "nap" = forage, marshals, battles and units on. Script: `runs/eu/matrix.sh`; all rows are in `runs/eu/summary.txt`.

- **It isn't specific to Europe under fixed cards.** The earlier Europe numbers (0.419 and 0.38 against hahn) used escalating cards. With fixed cards, default greedy *beats* hahn on both Europe maps in plain rules (0.514, 0.538). It loses to wolf everywhere except twin-seas, and worst on gen-1-42 (0.375).
- **Diagnosis from traces** (`tools/agent_profile.py` and two scratch scripts, 40 logged plain Europe games against wolf):
  - Greedy leads in income at round 3 in 21 of 40 games, but converts only 6 of them. By round 9 wolf leads 28 to 10 (income 10.1 against 6.0).
  - Greedy is the first player out in 28 of 40 games.
  - **The cause is shape, not valuation or placement:** 89% of greedy's territories are borders, against 70% for wolf. Its armies are scattered in stacks of 2–3, with the largest stack 12% of its armies (wolf's is 17%).
  - Every conquest with P(win) ≥ 0.6 scores at least 1 − loss, so greedy chains into any weak neighbour and ends up spread thin and indefensible. It never completes regions, while wolf's cluster and enemy-neighbour features keep its territory compact.
- **Parameter sweeps don't fix it** (all within ±0.04 of default against wolf): `attack_threshold` 0.5 or 0.75; `card_value` 0.5 or 3; `defence_weight` 1.5; `loss_cost` 0.4. Moving every army forward when occupying (instead of greedy's split by threat): +0.04 on Europe, no change elsewhere.
- **New option `compact_weight`** (`greedy.rs`, `border_change`): a conquest scores `compact_weight` less if the conquered territory becomes a border, and `compact_weight` more for each of our borders it turns interior. Default 0, so logs and golden hashes are unchanged.
  - Weights 0.75–1.25 are all good; 2 is too much (greedy stops expanding: Europe 0.29).
  - With it, `attack_threshold` 0.7 helps too (alone it doesn't).
  - The mechanism checks out (plain Europe against wolf, 40 games): borders 89% → 76% of greedy's territories, income at round 9 6.0 → 9.3, first out 28 → 16 of 40.

| rules | map | vs wolf: default | c1 | **c1t7** | vs hahn: default | c1 | **c1t7** |
|---|---|---|---|---|---|---|---|
| plain | europe-napoleonic | .406 | .490 | **.515** | .514 | .601 | **.635** |
| plain | europe-naval | .432 | .493 | **.535** | .538 | .640 | **.610** |
| plain | twin-seas | .526 | .546 | **.522** | .600 | .635 | **.656** |
| plain | gen-1-42 | .375 | .487 | **.506** | .426 | .611 | **.640** |
| nap | europe-napoleonic | .396 | .439 | **.493** | .551 | .597 | **.633** |
| nap | europe-naval | .347 | .421 | **.426** | .572 | .632 | **.654** |
| nap | twin-seas | .376 | .407 | **.499** | .528 | .592 | **.647** |
| nap | gen-1-42 | .356 | .458 | **.478** | .549 | .629 | **.625** |

c1 = `greedy:compact_weight=1`; c1t7 = `greedy:compact_weight=1,attack_threshold=0.7`.

**Head to head, c1t7 against default greedy** (2 against 2, 120 games each; `runs/eu/h2h.txt`):
- Fixed cards, plain rules: europe-napoleonic .615, europe-naval .613, twin-seas .578, gen-1-42 .628.
- Fixed cards, nap rules: .599, .606, .601 and .621 on the same maps.
- Escalating cards: europe-napoleonic .526, twin-seas .546, gen-1-42 .537.

**Recommendation:** make `compact_weight=1, attack_threshold=0.7` greedy's default. It is better on every map and rule set measured. Not done here, because it changes the golden logs, MCTS's greedy rollouts and priors, the learned-evaluation training data and the `difficulty` branch's calibration (the same reason the stack-clamp fix in "Attitudes" was left out).

**What remains:**
- On europe-naval with nap rules, 103 of 120 games against wolf hit the turn limit, and greedy scores .43. The Napoleonic rules don't work with the naval rules yet (untyped cargo, no embarking marshals; `docs/europe.md`, section 2).
- Against wolf, c1t7 is about even (.48–.53) rather than ahead.

**Engine bug fixed: landings under unit types.** An amphibious landing subtracted plain losses from the territory total and left the defender's cavalry and artillery counts (and its armies' sizes) untouched. The infantry count (`armies − cavalry − artillery`) then underflowed, and garrison blitzes from that territory looped forever with 0 dice. One europe-naval nap game logged 6.4 million blitzes, and the first matrix run hung on it.
- Now, with units on, a landing is fought with typed combat (cargo as infantry), and losses go through `take_home_losses`.
- With marshals but no units, the armies on the coast are cut to the new total (`fix_units`).
- Plain naval play is unchanged.
- New test: `napoleonic_rules_on_a_naval_map_keep_unit_bookkeeping` (engine `tests/naval.rs`).

## Europe 1805: phase 1 (2026-11-28, branch `europe`)

Phase 1 of `docs/europe.md`: the 1805 scenario on `europe-naval`, with the second-round decisions (one scenario, trade zones, reforms, minor powers, transports of 3). Default play is unchanged (golden logs pass).

**What was built:**
- **Scenarios in the map file** (`MapDef.scenarios`, `crates/engine/src/scenario.rs`): nations per seat with names, colours, territories and armies, named marshals with army sizes, starting ships, reforms, minor powers and their goals, and trade zones. Names, not ids, so map rebuilds keep them. Written by `tools/mapbuild/naval_maps.py` (`EUROPE_1805`, `--only-europe`).
- **`SetupMode::Scenario`** and the **`napoleonic-europe` preset** (`RulesConfig::preset`, `--rules napoleonic-europe` or `{"preset": ..., overrides}`): fixed cards, forage, marshals, battles, units, naval with transports of 3, 30 rounds.
- **Minor powers, one seat each** (8: Sweden, Denmark, Hanover, Bavaria, Switzerland, Papal States, Naples, Sardinia), after the 7 majors, so 15 seats. The engine's seat limit is now 16 (was 8; the only limit found, also in the play server). A minor has its own income (home territories held, halved, rounded up), no cards (an eliminated player's cards go to the discard pile if a minor took the last territory), no placement, and a game is won when one major is left.
- **The `minor` agent** (`crates/ai/src/minor.rs`): reinforces where threatened within forage limits, attacks only to retake home (1.5:1) or for its goal (Sweden: Norway at 2:1, at most one territory beyond home), never fortifies. MCTS plays minors with it, with no tree nodes, and counts its rollout horizon in major turns.
- **Trade zones** (`GameState::zone_controller`, `trade_income`): a fleet there and no other player's fleet, plus a coast on the zone; checked at the start of the owner's turn, logged as `trade_income` events.
- **Reforms** (`Action::Reform`, `Event::Reformed`): Russia −2 for 6 points, the Ottomans −1 for 4. Greedy, wolf and hahn reform when the penalty times the rounds left (capped at 10) exceeds the cost (`ai::util::reform_action`); greedy checks it before an invasion plan spends the pool. MCTS has it as a tree move.
- **Results:** minors are left out of placements, `results.csv` (rows for major seats only), the arena's scores (draw-score survivors count majors only), `tools/rescore.py` (unchanged: it reads `results.csv`), `tools/fun_stats.py`, the learned evaluation's softmax, MCTS's evaluation and `arena features` rows. Tournaments rotate agents over the 7 major seats and add the minors per game (`arena::minor_seats`). Attitudes were not touched (`crates/ai/src/attitudes.rs` belongs to the `difficulty` branch): the minor agent has no attitude role, but the tracker still sees minor seats as players.
- **Logs:** the header marks minor players (`"minor": true`); the setup line has `scenario`, `nations`, `marshal_names`, `ships` and `trade_zones` (`docs/log-format.md`). The viewer and the play page name and colour seats by nation (minors in greys), and read the starting ships; old logs work as before. Sample: `viewer/samples/europe-1805-s5.jsonl` (8 rounds); test `viewer/test/scenario.test.mjs`.
- **Tests:** `crates/engine/tests/scenario.rs` (setup matches the scenario, trade control and income cases, reform, minor income, 20 random games with no minor cards and major-only placements, presets) and `scenario_tournament_rotates_majors_and_adds_minors` (arena: rotation, minor seats, log header, resume).
- **New tool:** `tools/europe_stats.py` (per-nation place score, by agent; game length; minors attacked, taken, retaken; trade income by zone and gainer; reform timing; Britain invaded).

**Measurements** (script `runs/europe1/run.sh`; summaries in `runs/europe1/*/summary.txt`). Place score is (6 − place) / 6 over the 7 majors, so 0.5 is average.

| nation | 7 greedy (200 games) | 7 greedy, 100 rounds (100) | mixed field (210) |
|---|---|---|---|
| France | 0.358 | 0.382 | 0.436 |
| Britain | **0.816** | **0.860** | **0.742** |
| Austria | **0.164** | **0.167** | **0.243** |
| Prussia | **0.247** | **0.220** | **0.306** |
| Russia | 0.590 | 0.567 | 0.495 |
| Spain | 0.640 | 0.630 | **0.673** |
| Ottomans | **0.685** | **0.675** | 0.605 |

Mixed field: greedy, wolf and `mcts:eval=learned,iterations=100`, 30 deals in all 7 rotations. Agent scores: wolf 0.617, MCTS 0.527, greedy 0.403 (draw scores 0.590, 0.565, 0.396). Per nation and agent (greedy / MCTS / wolf): France .32/.46/.58, Britain .78/.67/.76, Austria .16/.37/.24, Prussia .12/.48/.41, Russia .38/.46/.70, Spain .56/.65/.87, Ottomans .51/.60/.76.

- **Balance:** outside the 0.35–0.65 target, Britain is far too strong and Austria and Prussia too weak in every field; the Ottomans (greedy) and Spain (mixed) are a little high. Britain is safe behind the sea and greedy's landings take minor and coastal territory, while Austria and Prussia are the buffers everyone attacks. Britain wins 12 of the 14 conquests in 7-greedy games (in 25 rounds at the fastest, ending with 55 income).
- **Game length:** with the 30-round limit, 93% (7 greedy) and 96% (mixed) of games hit it; mean 30.6–30.8 rounds. With a 100-round limit (7 greedy), 63% still hit it; the decided games end at 26–100 rounds, 25 of the 37 won by Britain. Victory cities (phase 3) are needed to decide games.
- **Minors** per game (7 greedy / mixed): 23.5 / 34.2 battles fought on minor territories; 10.1 / 12.7 minor territories taken by majors (France takes most: 4.3 / 5.2); minors retake 1.3 / 2.1 territories; 0.5 / 0.4 goal captures (Sweden into Norway); 5.6 / 6.6 of the 8 minors are eliminated by round 30 (7.3 by round 100). The minors slow the first rounds but don't last.
- **Trade income** (turns paid per game, 30 rounds): Britain keeps the Channel 24 / 23 turns and the North Sea 20 / 15, but the North Atlantic only 10 / 9, because its fleet leaves the zone (greedy's fleet jobs ignore trade). Spain holds the Iberian Atlantic only 1.8 turns with 7 greedy (8.0 in the mixed field); Britain's fleets take it 1.6 turns. Captures by others are rare (Spain 1.0 turns of the Channel in the mixed field; Russia and the Ottomans each about 2 turns in 100-round games).
- **Reforms:** greedy and wolf reform Russia in round 1 every game (6 points: its whole first turn). The Ottomans reform in round 4–5 on average (up to 11): they usually lose a territory of the Ottoman Empire before their first turn, and with the region bonus gone the pool is below 4. MCTS reforms much less (Russia 23 of 60 games, mean round 8; Ottomans 26 of 60, round 14).
- **Britain invaded** (a British Isles territory taken): 90 of 200 (7 greedy), 70 of 210 (mixed). The target was "possible but rare"; this is with transports of 3 and untyped cargo.
- **MCTS cost:** about 20 s per game for each MCTS seat at 100 iterations on a loaded machine; no illegal actions or crashes after the fixes below.

**Rule interactions found:**
- A minor holding none of its home has 0 income, and the engine offered `place 0`: such a turn now starts in the attack phase (only possible for minors).
- A minor that took a major's last territory inherited its cards, which led to the same `place 0` with cards in hand (it crashed an MCTS run): minors now never take cards.
- `arena features` can't replay naval games with unit types (unit types diverge at the first typed landing), with or without the scenario. Pre-existing (untyped cargo, phase 4); no workaround needed for play.
- Marshals can't embark and cargo is untyped (phase 4). Play is legal anyway; Britain lands garrison units only.

**What's not done:** marshal names in the viewer's badges and action text; trade zones and reforms on the map; the play page's human controls for reform (human seats can't play marshals on any map yet, so the scenario isn't humanly playable); victory cities (phase 3); naval × Napoleonic (phase 4).

## Europe 1805: phase 3 (2026-11-28, branch `europe`)

Phase 3 of `docs/europe.md` (victory cities) together with the user's answers to the phase 1 findings (`docs/europe.md`, "Phase 3 decisions"). Default play is unchanged (golden logs pass); the `napoleonic-europe` preset now has victory cities on (`scenario_rules.victory_vp: 9`).

**What was built:**
- **Victory cities:** scenario field `victory_cities` (territory to city, 16 cities, capitals 1 VP like any city), rule `scenario_rules.victory_vp` (0 off; preset 9). Sudden death: a major power with at least 9 VP at the end of a round wins (`EndReason::Victory`, `winner` set; the most VP wins if several qualify). At the round limit, placements go by VP, then territories, then armies. `GameState::vp`, `vp_total`, `vp_cities`. The arena counts a Victory game as decisive (draw and decisive scores, the "hit the turn limit" count); `tools/rescore.py` already treated anything but `turn_limit` as decisive; `results.csv` writes `victory`.
- **Trade VP (option):** `scenario_rules.trade_vp` VP per trade zone collected.
- **The Americas:** off-map sea `West Indies` on `europe-naval` (no coasts, lanes to the North Atlantic and the Iberian Atlantic; last sea id, so other ids are unchanged), scenario field `colonies` (`{"West Indies": 2}`), paid to a controller with any port (`GameState::trade_port`). With `scenario_rules.colonies`, Britain's North Atlantic fleet starts in the West Indies (`ShipStart.colonial_sea`).
- **Marshal options:** `marshals.battle_dice` (extra melee dice hitting on 2, `battle_dice` per level gained, `movement - 1 + supply + pending`, for the attacking lead marshal and the defending marshal; unit types only; `battle_p_win` counts them as extra infantry) and `marshals.dead_stay_dead` (killed marshals never return).
- **Reform options:** `scenario_rules.reform_success` (a roll on the dice after paying; `reformed` event with `failed: true`; no roll at chance 1, so default games draw the same dice) and `scenario_rules.reform_cost_factor`. The heuristic rule (`ai::util::reform_action`) multiplies the payback by the success chance.
- **Agents:** greedy's `vp_weight` (3: a city is worth 3 more territories as a target, 10 more when it reaches or blocks sudden death; defence pressure on own cities ×2) and `trade_weight` (2: the fleet job "hold or raid trade": a fleet move scores the trade income it gains, or denies an enemy at half weight, and leaving a zone we collect costs it). Both are new fields, only active with victory cities or trade zones, and left out of logs at default (greedy's existing defaults untouched). Features `vp_share` (built-in weight 3.0, hand-set) and `trade_share` (0, not fitted): learned-eval MCTS values VP through them; the shares evaluation adds the VP share at `w_income` weight when victory cities are on.
- **Viewer:** a gold star on each victory city's territory, the city in its label, `★N VP` per nation in the player legend, "Victory cities" as the result reason, failed reforms in the action text. New sample `viewer/samples/europe-1805-s5.jsonl` (8 rounds, colonies on).
- **Tests:** engine (`scenario.rs`: VP counts, sudden death at the end of the round only, VP tie-break at the limit, trade VP, colonies, risky and costlier reform; `marshals.rs`: dead marshals stay dead; `units.rs`: battle dice), viewer (`scenario.test.mjs`).
- **Tools:** `tools/europe_stats.py` adds how games end, sudden-death winners, final VP, failed reforms, marshals killed and captured, army battles, and sea names.

**Measurements, 7 greedy** (`runs/europe3/run.sh`, 400 games each, seed 41; summaries in `runs/europe3/*/summary.txt`). Place score (6 − place) / 6, target 0.35–0.65. "TL" is the share of games reaching round 30.

| run | TL | rounds | Fra | Bri | Aus | Pru | Rus | Spa | Ott | Britain invaded |
|---|---|---|---|---|---|---|---|---|---|---|
| no VP, no trade job (phase 1 rules) | 96% | 30.9 | .362 | .843 | .170 | .226 | .583 | .627 | .691 | 194 |
| no VP, trade job | 94% | 30.7 | .343 | .899 | .196 | .274 | .535 | .605 | .648 | 24 |
| VP 9, no trade job | 40% | 25.2 | .390 | .758 | .161 | .193 | .612 | .702 | .685 | 65 |
| **VP 9 (preset)** | **37%** | **26.1** | .350 | .819 | .228 | .158 | .562 | .717 | .666 | 12 |
| VP 8 | 27% | 23.4 | .339 | .796 | .217 | .179 | .584 | .720 | .665 | 10 |
| VP 9 + trade VP | 19% | 19.8 | .334 | **.919** | .216 | .168 | .556 | .671 | .635 | 8 |
| VP 9 + colonies | 38% | 26.2 | .332 | .855 | .238 | .164 | .530 | .692 | .689 | 25 |
| VP 9 + battle dice 1 | 44% | 26.5 | .345 | .810 | .203 | .180 | .561 | .718 | .684 | 15 |
| VP 9 + battle dice 2 | 52% | 27.5 | .357 | .810 | .208 | .200 | .552 | .698 | .675 | 12 |
| VP 9 + dead stay dead | 39% | 26.2 | .366 | .819 | .214 | .148 | .561 | .708 | .684 | 11 |
| VP 9 + dice 1 + dead | 45% | 26.4 | .355 | .812 | .188 | .194 | .544 | .716 | .692 | 15 |
| VP 9 + reform 50% | 40% | 25.9 | .328 | .802 | .254 | .188 | .527 | .725 | .676 | 10 |
| VP 9 + reform cost ×2 | 40% | 26.4 | .353 | .822 | .246 | .262 | **.371** | .700 | .746 | 9 |

- **Victory cities decide games:** the turn limit falls from 94% to 37% (27% at 8 VP), mean 26 rounds; sudden death comes at round 23 on average (earliest 7). Winners with the preset: Britain 79, Ottomans 72, Spain 52, Russia 41, Austria 5, France 1, Prussia 1 (of 251). Final VP per game: Britain 4.3, Spain 3.2, Ottomans 3.1, Russia 2.1, Austria 0.6, France 0.4, Prussia 0.2. France loses Paris, Amsterdam and Milan to everyone's pressure: greedy France is not the strong centre it should be (balance, phase 5).
- **The trade job works:** Britain's North Atlantic is held 23–28 turns a game (was 9.5), Spain's Iberian Atlantic 5.5 (was 1.6). Side effect: British fleets now stay home, which nearly stops invasions of Britain (194 → 24 of 400 without VP, 65 → 12 with VP) and makes Britain stronger without VP. Few raids by others: the other powers have one or two fleets and greedy builds no fleets to raid.
- **The Americas don't distract Britain with these agents:** Britain holds the West Indies 23 turns a game and gets stronger (.819 → .855; wins 139 of 250 sudden deaths). Spain raids it 0.5 turns a game, France never. Two variants tried and dropped: greedy building fleets to raid (`raid_build_value`: Britain .797 → .882 with colonies, and fewer decided games, because one new raider never reaches the attack threshold against Britain's fleets) and France's Biscay fleet starting in the West Indies too (Villeneuve, 1805; a scratch map: Britain .853, it brings a second fleet and wins the box back). France has no navy to raid with, and greedy won't build one.
- **Stronger marshals make games less decisive, not more:** battle dice 1 and 2 raise the turn limit from 37% to 44% and 52%. The bonus also goes to defending marshals, who level from defensive wins, and agents' attack odds don't count it, so attacks on experienced defenders fail more. Permanent death changes nothing measurable (killed marshals ~5 a game, mostly late; a nation keeps the others).
- **Reform:** at a 50% success chance agents still reform Russia at once (round 3.2 mean to succeed, 372 of 400 games; ~1 failure per game), with the Ottomans the same; Russia's score .562 → .527. At double cost (12 and 8) Russia reforms in only 91 of 400 games (round 6.9) and drops to .371, while the Ottomans (8 points) still reform in 398 games at round 6. The payback rule still says yes (2 × 10 > 12), but Russia's pool is 6 with the penalty, so it can reform only in a turn with card trades or more land: a doubled cost turns the reform from a first-turn tax into something Russia mostly never affords.
- **Trade VP:** decides 81% of games, but Britain starts with 4 VP and wins 205 of 325: it amplifies the strongest nation. Not recommended now.

**Measurements, mixed field** (greedy, wolf, `mcts:eval=learned,iterations=100`; 30 deals in all 7 rotations, 210 games each, seed 42; about 2.5 minutes a run):

| run | TL | rounds | Fra | Bri | Aus | Pru | Rus | Spa | Ott | Britain invaded | greedy / MCTS / wolf |
|---|---|---|---|---|---|---|---|---|---|---|---|
| phase 1 (no VP, no trade job) | 96% | 30.8 | .436 | .742 | .243 | .306 | .495 | .673 | .605 | 70 | .403 / .527 / .617 |
| **VP 9 (preset)** | **17%** | **21.2** | .353 | .623 | .231 | .302 | .557 | .775 | .659 | 17 | .420 / .525 / .595 |
| VP 9 + battle dice 1 + dead stay dead | 19% | 21.1 | .392 | .627 | .210 | .271 | .565 | .783 | .652 | 10 | .409 / .536 / .600 |
| VP 9 + colonies | 19% | 20.7 | .390 | .649 | .200 | .257 | .557 | .772 | .674 | 23 | .441 / .505 / .584 |
| VP 9 + reform 50% | 20% | 21.5 | .371 | .647 | .223 | .275 | .546 | .785 | .652 | 19 | .420 / .521 / .600 |

- With MCTS and wolf in the field, **83% of games end by sudden death**, at round 19 on average. Winners: Spain 67, Ottomans 47, Russia 41, France 11, Britain 5, Prussia 3, Austria 1. Britain's place score falls into the target (.62); Spain (.78) is now the strongest and Austria (.23) and Prussia (.30) stay weakest (balance, phase 5).
- Colonies in the mixed field: Spain raids the West Indies 2.4 turns a game, the Ottomans 0.5, France 0.3; Britain holds it 13 turns and still gains (.623 → .649, sudden-death wins 5 → 15).
- Marshal options: no measurable effect on decisiveness in the mixed field either (TL 17% → 19%).
- Reform timing: MCTS reforms Russia in 22 of 60 games (round 9.5) and the Ottomans in 21 of 60 (round 15) with certain reform; with 50% risk, 12 of 60 (round 10.8, 2 failures) and 8 of 60 (11 failures). Greedy and wolf keep reforming early (Russia round 2.4–2.9 to succeed, about one failure in two games).

**Recommendations:**
1. **Victory cities at 9 VP: keep** (in the preset). They take the turn limit from 94–96% to 37% (7 greedy) and 17% (mixed). 8 VP decides more (27% with 7 greedy) if shorter games are wanted.
2. **The Americas as built: keep off.** It's a gift to Britain, not a distraction: nobody has the fleets to raid it, and greedy won't build them. To make it work, one of: (a) a privateering rule (an enemy fleet in the box, even outnumbered, stops Britain's colonial income without needing to win a battle), so a single French or Spanish fleet distracts several British ones; (b) give France and Spain colonial squadrons and teach greedy to build raiders (tried: one raider never reaches the attack threshold, so it needs (a) or group fleets from phase 4); (c) wait for phase 4 (ship groups) and redo.
3. **Stronger marshals (battle dice): don't adopt.** They make games less decisive (TL 37% → 44% at 1 die, 52% at 2), because defending marshals level too and agents' attack odds ignore the bonus. An attacker-only bonus would be the variant to try if wanted. **Dead stay dead: neutral** (no measurable effect); adopt only for flavour.
4. **Trade:** keep greedy's hold-or-raid job (it holds the North Atlantic 23 turns a game instead of 9) and `trade_share` at weight 0 until a refit. **Trade VP: don't adopt** (Britain starts at 4 VP and wins half the games). Note the side effect: with British fleets holding the home zones, **invasions of Britain drop** from 194 to 12–24 of 400 (7 greedy) and to 17 of 210 (mixed); the user wanted invasions kept, so `trade_weight` may need lowering, or the Channel's value balancing against the invasion threat.
5. **Reform: risky reform at 50%** is the gentler change: heuristic agents still reform early but lose about one turn of points in two games, and MCTS mostly declines. Doubling the cost makes Russia's reform nearly unaffordable (91 of 400 games) and sinks Russia (.56 → .37), so if costs rise, rise less (×1.5: Russia 9, Ottomans 6).

## Merge of `difficulty` and `europe`; overflow checks (2026-11-28)

Both branches merged into master. The rules parsers were combined: `RulesConfig::parse_arg` takes a preset name or JSON (optionally with `"preset"`), and JSON fields missing come from `RulesConfig::standard()` (fixed cards); the play server does the same.

**Run tests with overflow checks.** Agents ran `cargo test --release`, which wraps integer overflow silently, so an `armies - 1` underflow on a just-conquered territory (owned, 0 armies, during Occupy) in greedy's naval/invasion code, the sea map and wolf went unnoticed (debug builds panicked; fixed with `saturating_sub`, goldens unchanged). Use:

    CARGO_PROFILE_RELEASE_OVERFLOW_CHECKS=true CARGO_TARGET_DIR=target-ovf cargo test --release --workspace

## Europe 1805: round 4 (game lengths, unrest) (2026-11-28, branch `europe`)

The user's fourth-round decisions (`docs/europe.md`, "Round 4 decisions"). Golden logs unchanged (default play untouched).

**What was built:**
- **The Americas removed:** the West Indies sea, `ScenarioDef.colonies`, `ShipStart.colonial_sea`, `scenario_rules.colonies`, their test and the viewer test exception. `europe-naval` has 13 seas again (no other id changed). Phase 3 logs with colonies can't be replayed by the engine any more.
- **Preset:** risky reform at 90% (`reform_success: 0.9`, costs unchanged), dead marshals stay dead; battle dice stay off.
- **Game lengths:** `scenario_rules.length` = `short` (sudden death at 7 VP), `middle` (9, the default) or `total` (no sudden death; VP still order the round-limit placements and guide the agents). Presets `napoleonic-europe-short`, `-middle` (= `napoleonic-europe`), `-total`; or `{"preset": ..., "scenario_rules": {"length": "short"}}` in the arena and the play server (which now accepts `scenario_rules` on top of a preset). `victory_vp` still overrides as a number. The setup line has `victory_vp` (0 for total) and `game_length`.
- **Domestic unrest** (`scenario_rules.unrest`, off by default; `docs/europe.md`, "Domestic unrest"): Britain's unrest rises at the start of each British turn by 1 (2 as income leader); `appease {amount}` lowers it 1 per point; at 6 or more at the end of the turn a random British home territory without a British marshal revolts to the **Radicals** (16th seat: a minor with no starting land, asleep until a revolt, home = the British Isles, played by `minor`) with 3 armies, the garrison is lost and unrest resets. Events `unrest`, `appeased`, `revolt`; a revolt of Britain's last territory eliminates it. Picked on the game dice only when a revolt happens.
  - First version raised unrest at the end of the turn; agents paid for the expected rise, but the income leader changed during the turn and greedy Britain revolted twice a game while paying. Moving the rise to the start of the turn fixed it.
- **Agents:** `ai::util::appease_action` (greedy, wolf, hahn): pay exactly what brings unrest under the threshold, if the pool covers it and a revolt is possible. MCTS: that amount as a tree move (or not).
- **Viewer:** "⚑ unrest N/6" in the legend, appease and revolt text, revolts change owners, the rebel seat starts out of play; sample regenerated with unrest on. `docs/log-format.md` updated.
- **Tests:** engine `scenario.rs` (lengths and presets, total domination, unrest off by default, rise and leader rise, appease amounts, revolts on the dice and deterministic, marshals keep order, elimination by revolt, random games with unrest), arena (16 seats, rebels, game length), play (`scenario_rules` on a preset), viewer (unrest state and text).
- **Tools:** `tools/europe_stats.py` adds appease points, revolts, rebels, and invasions of Britain counted for major powers only (games and territories per game). Runs: `runs/europe4/run.sh` (greedy spelled out as `greedy:attack_threshold=0.6,compact_weight=0`, so the `retune` defaults don't change it); summaries in `runs/europe4/*/summary.txt`, table in `runs/europe4/table.md`.

**Measurements** (preset with risky reform 90% and dead marshals; 7 greedy: 400 games, seed 41; mixed field greedy / wolf / `mcts:eval=learned,iterations=100`: 210 games, seed 42). TL = share of games reaching round 30.

| run | TL | rounds | Fra | Bri | Aus | Pru | Rus | Spa | Ott | Britain invaded: games (terr/game) |
|---|---|---|---|---|---|---|---|---|---|---|
| greedy VP 7 (**short**) | 12% | 19.9 | .328 | .767 | .199 | .182 | .601 | .758 | .665 | 9 (0.06) |
| greedy VP 8 | 30% | 24.2 | .334 | .801 | .226 | .172 | .543 | .725 | .700 | 9 (0.05) |
| greedy VP 9 (**middle**) | 44% | 26.5 | .321 | .818 | .234 | .181 | .545 | .720 | .680 | 10 (0.06) |
| greedy VP 10 | 55% | 28.0 | .325 | .823 | .228 | .169 | .535 | .723 | .697 | 12 (0.08) |
| greedy VP 11 | 62% | 29.0 | .333 | .835 | .229 | .167 | .525 | .718 | .693 | 13 (0.12) |
| greedy **total** | 94% | 30.8 | .340 | .851 | .235 | .171 | .523 | .698 | .684 | 14 (0.16) |
| greedy middle + unrest | 48% | 26.6 | .357 | .738 | .213 | .167 | .553 | .767 | .706 | 22 (0.17) |
| greedy short + unrest | 15% | 19.8 | .351 | .703 | .199 | .195 | .602 | .778 | .671 | 12 (0.07) |
| greedy total + unrest | 98% | 30.9 | .354 | .781 | .208 | .168 | .537 | .748 | .703 | 24 (0.26) |
| greedy middle, trade_weight 1 | 43% | 26.1 | .352 | .797 | .201 | .182 | .567 | .714 | .688 | 30 (0.21) |
| greedy middle + unrest, trade_weight 1 | 44% | 26.2 | .376 | .740 | .197 | .172 | .557 | .738 | .718 | 34 (0.27) |
| mixed VP 7 (**short**) | 4% | 15.6 | .375 | .579 | .205 | .288 | .644 | .767 | .641 | 9 (0.12) |
| mixed VP 8 | 10% | 18.2 | .360 | .605 | .204 | .247 | .619 | .791 | .674 | 14 (0.18) |
| mixed VP 9 (**middle**) | 19% | 21.1 | .359 | .630 | .210 | .270 | .606 | .775 | .650 | 14 (0.24) |
| mixed VP 10 | 27% | 22.6 | .361 | .654 | .217 | .275 | .588 | .764 | .640 | 17 (0.27) |
| mixed VP 11 | 32% | 24.1 | .363 | .686 | .207 | .283 | .578 | .747 | .636 | 15 (0.28) |
| mixed **total** | 98% | 30.9 | .366 | .763 | .210 | .283 | .565 | .716 | .598 | 24 (0.65) |
| mixed middle + unrest | 21% | 21.1 | .354 | .613 | .221 | .262 | .609 | .789 | .652 | 17 (0.32) |
| mixed short + unrest | 6% | 15.4 | .387 | .551 | .209 | .252 | .662 | .779 | .660 | 12 (0.24) |

Agent scores (mixed, greedy / MCTS / wolf): .422 / .524 / .592 at middle, .401 / .523 / .626 at total; unrest leaves them about the same.

- **Lengths:** each VP of threshold adds about 2–3 rounds. Short 7 (20 rounds greedy, 16 mixed, nearly always decided), middle 9 (27 / 21 rounds, 56% / 81% decided), total (the round limit almost always; conquests 6% greedy, 2% mixed). Total domination favours Britain most (.851 greedy, .763 mixed): with no sudden death, the safe island wins on VP at the limit. Short helps Russia and Spain and hurts Britain (.579 mixed).
- **Unrest, 7 greedy (middle):** Britain pays about 1.2 points a turn (33 points a game) and almost never revolts (1 revolt in 400 games). Britain .818 → .738 (short .767 → .703, total .851 → .781); Spain gains most (.720 → .767). Invasions of Britain 10 → 22 games of 400 (fewer armies at home).
- **Unrest, mixed (middle):** greedy Britain pays 26 a game, wolf 13 and MCTS 14, and wolf and MCTS sometimes let it revolt: 28 revolts in 25 of 210 games (round 14.5); Britain retakes few (0.07 a game), the rebels hold 0.19 territories a game at the end. Britain .630 → .613; per agent, Britain .72 greedy, .52 MCTS, .55 wolf. Invasions 14 → 17 games (0.24 → 0.32 territories a game).
- **Trade weight:** lowering greedy's `trade_weight` from 2 to 1 (not changed; tested only) triples invasions of Britain (10 → 30 games) but changes Britain's score little (.818 → .797); with unrest too, 34 games and Britain .740.

**Recommendations:**
1. **Lengths: short 7, middle 9 (default), total** as built. Short gives a 15–20 round game; middle keeps the phase 3 default (most games decided); total is for long games and favours Britain.
2. **Unrest: adopt in the preset.** It is a real cost for Britain (about a tenth of its income with greedy) that grows when Britain leads, cuts Britain's greedy dominance (.82 → .74), and roughly doubles invasions with greedy without making them common. With MCTS and wolf it brings occasional revolts, which give the game events. If Britain should feel it more, raise the leader rise (2) or lower the threshold (5).
3. **Invasions of Britain** are still rare (2–6% of games with greedy, 6–8% mixed; target 5–20%). Unrest helps a little. Options: lower greedy's `trade_weight` to 1 (triples invasions, small cost to Britain; a default change to agree with the `retune` branch), value the invasion threat against the Channel in the fleet job, or wait for ship groups and marshals embarking (phase 4), which make landings stronger.
4. Balance stays off target (Britain and Spain high, Austria and Prussia low): phase 5.

**Open questions for the user:** put unrest in the preset? Is "a marshal keeps order" right (Britain can protect two of five home territories for free)? Should the Radicals get a goal or income beyond the British Isles, or join France (a French landing helped by the revolt)? Lower greedy's `trade_weight` for more invasions?

## Greedy retune, recalibration, homogeneous AI fields (2026-11-28, branch `retune`)

Standard setup throughout (four maps, 4 players, fixed cards, duplicate format). Scripts in `runs/retune/` (`sanity.sh`, `cal.sh`, `sweep.sh`, `homog.sh`, `pcheck.sh`; `summ.py` makes the one-line summaries in `*-summary.txt`); logs gzipped.

### Greedy's new defaults

`compact_weight=1, attack_threshold=0.7` (was 0 and 0.6), as recommended in "Greedy on Europe". This changes every default greedy seat and MCTS's greedy rollouts and priors (`MctsAgent` builds its greedy from `GreedyConfig::default()`).

- **Logs keep their meaning.** Greedy's `config()` writes the effective config, but skipped `compact_weight` when it was 0, so an old log without it would now read as 1. `compact_weight` is now always written, and docs/log-format.md says that a greedy config without it means 0. `attack_threshold` was always written. Nothing reads configs back into agents, and a spec string (`greedy`) always means the current defaults. The MCTS config doesn't name its rollout greedy, so an MCTS log from before today means rollouts by the old greedy; noted in docs/log-format.md.
- **Old greedy is reproducible:** `greedy:compact_weight=0,attack_threshold=0.6`. The new test `old_greedy_defaults_reproduce_old_logs` checks that it gives master 4c29a9e's logs exactly, every line after the header, in two lineups.
- **Golden hashes retaken** (`greedy_log_matches_golden`, `attitudes_off_logs_match_golden`). The scripted naval human test (`naval_one_human_vs_ais`) moved from seed 4 to seed 5: with seed 4 the scripted human was out before it ever loaded a ship.

Sanity check (2 against 2, 800 games each, team placement score ± 0.012):

| pairing | new greedy | other side | turn limits |
|---|---|---|---|
| new greedy vs old greedy | **.619** | .381 | 0 |
| new greedy vs wolf | **.507** | .493 | 0 |
| old greedy vs wolf | .417 | .583 | 0 |

This confirms the Europe-branch finding on the standard maps: about .60 head to head (.58–.63 there), and about even with wolf (old greedy lost .42 to .58).

**MCTS is relatively weaker now.** In the "off" mixed field (stand-in, P, greedy, wolf), P's score fell from .960 (179 of 192 wins) to .872 (154 of 192). Part of it is P itself: against the *old* greedy and wolf (`pcheck.sh`, same field as before) it now scores .917 (167 wins), so the new rollout/prior policy costs it about .04, and the stronger greedies take the rest. The learned evaluation was fitted on positions and outcomes from old-greedy play and rollouts, so **a refit looks needed** (not done here; next step).

### Difficulty recalibration

Fields H and M exactly as in "Difficulty levels, fixed cards as standard" (`runs/retune/cal.sh`). Full table in docs/attitudes.md ("Recalibration with the new greedy"). Stand-in win rate, old → new:

| level | H | M |
|---|---|---|
| off | .179 → .271 | .005 → .078 |
| Easy | .627 → .650 | .641 → .487 (**.622** with mercy 0.55) |
| Normal | .246 → .312 | .247 → .211 |
| Hard | .145 → .230 | .031 → .073 |
| Expert | .062 → .163 | .005 → .021 |

- **The stand-in itself got stronger:** it is a new greedy too, and in H it now beats a fair share with no attitudes at all (.271), because wolf is now the weakest seat. Every level moved up in H by about as much as "off" did, less at Easy.
- **Changed: Easy's MCTS mercy 0.5 → 0.55** (M .487 → .622; 0.6 gives .703). Mercy only acts on MCTS seats, so H is unchanged.
- **Kept: Normal.** H .312 is above .25, but pushing it down would put Normal below "off" (.271) and next to Hard (.230): `h_leader` 0.8 or 1 gives .273 / .276, `h_rest=-0.1` .302, both .295, `h_max=0.2` .316. The H value is high because the stand-in is stronger, not because Normal got kinder. M .211 is 1.7 se below .25; mercy 1.0 would give .242. If an absolute .25 in H matters more than the order of levels, `h_leader=1` is the knob.

## Europe 1805: round 5a (economy) (2026-11-28, branch `europe`)

The economy items of `plan.md` ("Economy and recruitment", "Home-province income", "Minor powers need a real chance", "Cards", the replay follow-ups) as rule options, on top of the `retune` merge (greedy's defaults `compact_weight=1, attack_threshold=0.7`). Design and data: `docs/europe.md`, "Economy (round 5a)". Golden logs unchanged (every option off by default; greedy's `trade_weight` only acts on trade zones).

**What was built:**
- **Options:** `region_bonuses: false`; `scenario_rules.province_income` (base values + home bonus ⌈home held ÷ 2⌉; scenario `province_values`, `home_income_per`); `scenario_rules.city_recruiting` (place, raise and build only at own cities, `away_cost` 2 outside home; an unspendable pool is lost), `home_recruiting`, `away_cost`; `scenario_rules.minor_turtle`; `scenario_rules.minor_fortress` (garrison cap and forage of a minor's capital); `card_bonus: "none"`. Engine helpers: `recruit_factor`, `place_cap`, `recruit_sites`, `nearest_recruit_site`, `build_factor`/`build_cost`, `province_income`, `capital_of`, `fortress_bonus`.
- **Scenario data** (`tools/mapbuild/naval_maps.py`): 22 recruiting towns besides the 16 victory cities; province values sized so undamaged incomes match the classic land incomes (France 10 instead of 9).
- **Agents:** greedy targets cities and caps counts by `place_cap`; greedy, hahn, wolf and the baseline agents send off-city placements to the nearest city (`util::legalize_placement`; MCTS's aggressive rollouts needed it too); MCTS offers full placements on every city; wolf scores full placements at a doubled price. The `minor` agent's turtle mode: capital first while threatened, fortify from a quiet territory (keeping 2) to the home province in most danger. Its first version (threat ×0.8, capital +2 always, 2 over forage, fortify anything) made minors die faster (2.65 → 1.27 surviving with greedy): it stripped quiet coasts and starved stacks.
- **greedy `trade_weight` 2 → 1** (user decision). Logs written before this with plain `greedy` played `trade_weight=2` (the field is left out of headers at its default).
- **Replay events:** `loaded.units` (types that boarded) and `army_size` (an army's size after musters, losses, attrition or boarding). The viewer and the Godot replay read both; replaying 20 new logs from events alone matches every `turn_end` marshal snapshot (61,966 checks, 0 mismatches; 28% of snapshots mismatched on round 4 logs without them).
- **Log setup:** `cities`, `province_values`, `home_income_per` when the options are on. Play prompt: `place.territories` lists only recruiting sites, `place.away`/`away_factor`, `build.zones[].cost_factor`; the play page offers "no cards".
- **Tools:** `tools/europe_stats.py` adds minors surviving (per minor), income per turn, reinforcements lost, and border share / land pieces of the majors at every round start. Runs: `runs/europe5a/run.sh` (configs by name), tables `runs/europe5a/table-greedy.md`, `table-mixed.md`.
- **Tests:** engine (`scenario.rs`: bonuses off, province income, city legality and costs, ships, lost pools, cards none, random games, home recruiting and away cost, fortress, army sizes and loaded types replayed from events, the preset), arena (every agent kind under the options).

**Measurements** (middle length, VP 9 unless named; 7 greedy: 400 games, seed 41; mixed greedy / wolf / `mcts:eval=learned,iterations=100`: 210 games, seed 42). TL = share reaching round 30; minors alive of 8 at the end; invaded = games in which a major took a British home territory; border share = owned territories next to someone else's; pieces = connected land pieces per major. `turtle-v1` is the first turtle; `fort3` = turtle + fortress 3; `all` = no bonuses + province income + city recruiting + turtle + no cards.

7 greedy:

| run | TL | rounds | Fra | Bri | Aus | Pru | Rus | Spa | Ott | minors alive | Britain invaded | border share | pieces |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| g-base | 41% | 25.5 | .251 | .722 | .192 | .233 | .650 | .806 | .647 | 2.65 | 7% | 0.60 | 1.64 |
| g-nobonus | 96% | 30.9 | .275 | .750 | .291 | .313 | .460 | .790 | .620 | 3.44 | 10% | 0.63 | 1.69 |
| g-prov | 22% | 23.0 | .388 | .678 | .113 | .249 | .559 | .730 | .782 | 3.02 | 4% | 0.57 | 1.54 |
| g-city | 83% | 29.7 | .262 | .735 | .134 | .196 | .740 | .818 | .615 | 2.72 | 12% | 0.60 | 1.66 |
| g-city1 | 44% | 25.4 | .274 | .726 | .195 | .218 | .692 | .815 | .580 | 1.85 | 16% | 0.59 | 1.68 |
| g-home | 92% | 30.4 | .302 | .715 | .085 | .245 | .654 | .819 | .679 | 3.00 | 8% | 0.60 | 1.62 |
| g-turtle-v1 | 34% | 25.0 | .281 | .698 | .226 | .205 | .644 | .814 | .633 | 1.27 | 8% | 0.59 | 1.68 |
| g-turtle | 41% | 25.3 | .262 | .735 | .221 | .204 | .668 | .784 | .626 | 2.54 | 8% | 0.60 | 1.66 |
| g-fort3 | 43% | 25.4 | .271 | .711 | .211 | .212 | .652 | .803 | .640 | 3.39 | 8% | 0.60 | 1.64 |
| g-nocards | 28% | 24.5 | .214 | .777 | .198 | .232 | .712 | .787 | .580 | 3.74 | 6% | 0.61 | 1.65 |
| g-prov-fort3 | 23% | 23.3 | .350 | .695 | .117 | .245 | .566 | .740 | .787 | 3.42 | 7% | 0.57 | 1.52 |
| g-prov-nocards-fort3 | 20% | 22.3 | .337 | .708 | .089 | .241 | .560 | .748 | .818 | 4.03 | 6% | 0.58 | 1.53 |
| g-econ-fort3 | 82% | 30.2 | .296 | .770 | .099 | .246 | .579 | .705 | .804 | 3.32 | 10% | 0.58 | 1.60 |
| g-all-fort3 | 81% | 30.1 | .276 | .811 | .107 | .265 | .577 | .690 | .774 | 3.69 | 8% | 0.59 | 1.59 |
| g-all-fort3-vp7 | 45% | 26.2 | .277 | .784 | .105 | .293 | .600 | .695 | .746 | 3.77 | 6% | 0.60 | 1.57 |
| g-all-fort3-vp6 | 17% | 20.6 | .265 | .751 | .120 | .347 | .608 | .698 | .712 | 3.91 | 6% | 0.61 | 1.55 |
| g-all-fort6 | 87% | 30.3 | .254 | .812 | .117 | .268 | .603 | .680 | .767 | 3.81 | 6% | 0.59 | 1.59 |
| g-all-away1 | 26% | 25.3 | .261 | .756 | .103 | .340 | .531 | .720 | .789 | 3.08 | 4% | 0.57 | 1.55 |
| g-all-home | 86% | 30.2 | .388 | .684 | .051 | .296 | .596 | .713 | .772 | 4.42 | 8% | 0.60 | 1.54 |
| g-all-home-unrest | 82% | 30.1 | .388 | .626 | .054 | .298 | .599 | .743 | .792 | 4.42 | 8% | 0.59 | 1.52 |

Mixed field:

| run | TL | rounds | Fra | Bri | Aus | Pru | Rus | Spa | Ott | minors alive | Britain invaded | border share | pieces |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| m-base | 29% | 22.9 | .325 | .619 | .213 | .295 | .589 | .833 | .626 | 2.94 | 8% | 0.57 | 1.39 |
| m-nobonus | 80% | 29.5 | .346 | .568 | .320 | .407 | .425 | .815 | .619 | 3.70 | 6% | 0.60 | 1.38 |
| m-prov | 25% | 23.6 | .449 | .599 | .163 | .304 | .531 | .726 | .727 | 2.90 | 9% | 0.55 | 1.35 |
| m-city | 74% | 29.3 | .447 | .564 | .128 | .317 | .675 | .783 | .585 | 2.63 | 5% | 0.55 | 1.35 |
| m-fort3 | 26% | 23.0 | .323 | .610 | .232 | .289 | .603 | .840 | .602 | 3.56 | 6% | 0.56 | 1.36 |
| m-nocards | 17% | 21.9 | .321 | .674 | .195 | .245 | .620 | .823 | .622 | 3.75 | 8% | 0.58 | 1.38 |
| m-prov-nocards-fort3 | 23% | 22.3 | .481 | .637 | .113 | .290 | .598 | .722 | .660 | 3.91 | 11% | 0.56 | 1.34 |
| m-all-fort3 | 76% | 29.5 | .530 | .513 | .098 | .484 | .532 | .715 | .629 | 3.66 | 5% | 0.55 | 1.29 |
| m-all-fort3-vp7 | 37% | 24.0 | .553 | .481 | .091 | .496 | .554 | .702 | .622 | 3.85 | 6% | 0.57 | 1.29 |
| m-all-away1 | 26% | 23.3 | .456 | .587 | .080 | .329 | .611 | .756 | .681 | 3.59 | 3% | 0.55 | 1.30 |
| m-all-home | 76% | 28.9 | .607 | .524 | .063 | .430 | .590 | .670 | .617 | 4.06 | 3% | 0.55 | 1.28 |

Agent scores (mixed, greedy / MCTS / wolf): base .470 / .473 / .572; prov+nocards+fort3 .475 / .485 / .553; nocards .485 / .528 / .494; city .451 / .454 / .619; all-fort3 .435 / .484 / .613; all-fort3 at VP 7 .428 / .490 / .618.

- **Region bonuses broke in round 1 for the middle.** In the classic economy Prussia earns 3.1 on its first turn with greedy (8 at the start: Austria takes a Prussian province first) and the Ottomans 2.0 (Russia breaks their region); the edge nations keep theirs. Bonuses alone off leave everyone at about 3 a turn: 96% / 80% of games reach the limit, though Austria and Prussia gain most (.19 → .29, .23 → .31 greedy).
- **Province income** keeps the start incomes (round 1: Prussia 7, Ottomans 6.9) and shortens games (TL 41% → 22% greedy, 29% → 25% mixed). It shifts strength to France (.25 → .39 greedy, .33 → .45 mixed) and the Ottomans (.65 → .78 greedy), and away from Russia and Spain; **Austria collapses** (.19 → .11, .21 → .16), squeezed by a richer France and Ottoman Empire. Border share falls a little (.60 → .57).
- **City-only recruiting with double cost makes games static:** TL 41% → 83% (greedy), 29% → 74% (mixed), and Austria drops further (.13). The double cost is the cause: at `away_cost` 1 the TL stays 44% (`city1`, `all-away1` 26%), and recruiting in every home province doesn't help (`home` 92%). Border share and pieces don't change (.60, 1.6): it slows conquest rather than reshaping borders. With everything on, sudden death at **7 VP** brings the length back to a middle game (TL 45% greedy, 37% mixed; VP 6: 17% greedy). In the mixed field that variant is the most even yet apart from Austria (France .55, Britain .48, Prussia .50, Russia .55, Ottomans .62, Spain .70), but greedy plays it poorly (.43; wolf .62) and 7 greedy stay uneven (Britain .78, Ottomans .75).
- **Minors:** turtle alone changes little (2.65 → 2.54); turtle + fortress 3 lifts survival to 3.4 / 3.6, and with province income (2 a turn) and no cards to 4.0 / 3.9 of 8 (from 2.65 / 2.94). Sardinia (8% → 80%), Sweden and the Papal States gain; **Hanover and Switzerland are still taken in almost every game** (France's neighbours with one territory), Bavaria in most. Fortress 6 adds little (3.81) and lengthens games. Minors now lose 14–19 reinforcements a game for want of room (all home territories full).
- **No cards** shortens games (TL 41% → 28% greedy, 29% → 17% mixed; 22.3 rounds with province income), keeps more minors alive (2.65 → 3.74: no card-driven conquest sprees), and moves balance little (Russia and Britain up a few points). MCTS gains most (.473 → .528 mixed).
- **Britain invaded:** 7% (greedy) / 8% (mixed) of games at base with `trade_weight` 1 (round 4 with 2: 2–6%); 6% / 11% with the preset's economy.
- **The new greedy defaults** (retune) with `trade_weight` 1, against the round 4 base (old greedy, `trade_weight` 2): TL 44% → 41%, Russia .55 → .65, Spain .72 → .81, Britain .82 → .72, France .32 → .25.

**Preset `napoleonic-europe` (switched on):** no region bonuses, province income, no cards, minor turtle with fortress capitals +3 (`prov-nocards-fort3`: TL 20% / 23%, 22 rounds; minors 4.0 / 3.9 alive). City recruiting stays an option (off), and unrest stays off as before.

**Recommendations:**
1. **Keep the preset's economy** (above). It keeps games decided, lets minors survive about half the time, and puts France where history wants it; its cost is Austria, which phase 5's "pairs" must lift first (candidates: higher Austrian province values or a fortress at Vienna, reform after defeat, British subsidies).
2. **Drop the cards** (done in the preset): shorter games, fewer swings, more minors alive, balance barely moved. Random events, if wanted, as a small separate system (ideas: a good harvest, +1 to +2 income for a nation that turn; a mutiny, a fleet lost or a garrison unit deserting; a windfall, British gold to a coalition partner; bad weather, a region's forage halved for a round, like winter; plague in a port; a royal death, a reform made cheaper).
3. **City-only recruiting: user decision.** As built (double cost away from home) it slows conquest so much that the middle length must drop from 9 to 7 VP (short to about 6). With that it gives the most even mixed field so far, but greedy plays it worst of the three agents (.43, wolf .62), so greedy's placement and marching would need work for it. Alternatives: `away_cost` 1 (cities only, no price penalty: little effect), or `home_recruiting` (no help).
4. Unrest: still recommended for the preset (round 4); not re-measured on the new economy beyond `all-home-unrest` (Britain .68 → .63 greedy).

**Open questions:** city recruiting with 7/6 VP lengths, or not at all? Austria's collapse under the province economy: fix with its values now, or with the phase 5 pairs? Should Hanover and Switzerland (always eaten) get more than a fortress, e.g. annexation penalties or guarantees (diplomacy)? Province values are a first guess (most provinces 0): is "conquest pays only through cities" the intended feel?

### Homogeneous AI fields

The stand-in against 3 × P (GM) or 3 × greedy (GG), with personality sets (all neutral, vengeful, trusting, opportunist, fearful, or mixed). Full tables and discussion are in docs/attitudes.md ("Homogeneous AI fields"); 95% intervals are ±.03 (GG, 800 games) and ±.05 mid-range / ±.01–.025 near 0 or 1 (GM, 384 or 192 games). Stand-in win rate, neutral sets:

| level | H (mixed heuristic) | GG | M (mixed with P) | GM |
|---|---|---|---|---|
| off | .271 | .250 | .078 | .010 |
| Easy | .650 | .666 | .622 | .776 (22 of 384 turn limits) |
| Normal | .312 | .204 | .211 | .443 (54 of 384 turn limits) |
| Hard | .230 | .193 | .073 | .010 |
| Expert | .163 | .069 | .021 | .005 |

- **Personalities:** at Normal, GG ranges .12 (fearful, trusting) to .39 (vengeful), and GM .44 (neutral, vengeful) to .94 (fearful). At Hard every set gives .19–.22 (GG) or .00–.01 (GM).
- **Mercy, not β, carries the levels against MCTS:** GM Easy: no attitudes .010, β only .125, β + mercy .776; Normal .010 → .016 → .443.
- **Mercy adds up:** it was calibrated with one MCTS seat in three, so three MCTS seats make Normal easy and stall 14% of games.
- **Fearful MCTS at Normal (.94)** comes from the mercy factor using the personality's leader pressure (0 for fearful), together with fear raising β toward a leading human.
- **Recommendations:**
  - make mercy field-aware (e.g. divided by the number of MCTS AIs alive);
  - at biased levels, use the level's own leader pressure and no fear or prey toward humans;
  - calibrate against the lineup the play server will actually use.

Not done here (they change the levels' design, so they're the user's call). The learned evaluation is not refitted (see above: it looks needed).

## Nations (phase 5b): merge with round 5a, agent support, sanity runs (2026-11-28, branch `nations`)

**Merge.** `master` (round 5a economy, greedy retune defaults) is merged into `nations`. The preset stays as master has it (province income, no region bonuses, no cards, city recruiting, turtling minors in fortress capitals); every 5b mechanic is a `nations.*` option, off by default. The 5b income term (Spain's decay penalty, the reform-after-defeat income) is applied on top of province income as well as on the classic income; subsidies are paid from the pool and received at the next turn, outside the income formula. The 1805 scenario now has 20 seats (5 rebel seats), so scenario logs from before phase 5b (16 seats) still read and replay from events but can't be re-simulated (Godot `resimulate` says so instead of panicking).

**Agents.** Shared rules in `crates/ai/src/util.rs`: `scenario_action` (appease unrest to stay below the threshold, reform when the horizon pays, counting a defeat reform's militia; a subsidy; one-unit garrisons on territories likely to rise and fall), `liberate_action` (liberating sympathetic rebels first: free territory and partisans), `subsidy_action` (a subsidiser that isn't the leader pays half its room to the friendliest major, β ≥ 0, bordering the leader, longer front first, then the poorer). Greedy, wolf and hahn use them (greedy also scores subsidy actions in its candidate list); MCTS keeps liberations whatever the blitz odds, the heuristic garrison placement, the needed appeasement, reforms and the heuristic subsidy in its reduced move set (greedy rollouts and priors play the same rules). Rebel seats are minor seats run by the `minor` agent; they retake their home except territory held by the nation they side with. Historical relations seed β for agents that play by attitudes (`personality=`), and stand in for β in the subsidy choice otherwise.

**Logs and viewers.** Events `uprising`, `liberated`, `subsidy`, `subsidy_received`, `reform_unlocked`, `reformed.reform/militia`, `unrest.home/invaded`, and the setup's `politics` block are in `docs/log-format.md`. The viewer applies them, writes their text, and shows subsidies and reforms in the player legend; Godot's replay applies them and a fresh all-options log matches the engine's re-simulation. `tools/europe_stats.py` reports uprisings, liberations, subsidies and reforms by kind.

**Tests.** Engine (`crates/engine/tests/nations.rs`): every option off by default, generic unrest reproducing round 4, the home and invader rises, Irish revolts, uprisings wearing down or taking, marshals keeping order and the near factor, liberation by attack and march, decay on both income models, reform after defeat by capital and by army loss, subsidies. Agents (`util.rs` tests): liberation first, garrisons, subsidy targets with and without historical relations, rebels sparing their nation. Arena: every agent kind (greedy, wolf, hahn, aggressive, passive, MCTS with both rollout policies) plays with all five options on; Godot: a 5b log replays exactly. Viewer: a synthetic replay of every 5b event.

**Sanity runs** (7 × greedy, 150 games each, seed 51, `runs/nations/run.sh`, table in `runs/nations/table.md`). Mean place score per nation (0.5 = even):

| run | France | Britain | Austria | Prussia | Russia | Spain | Ottomans | rounds | turn limit |
|---|---|---|---|---|---|---|---|---|---|
| preset | .353 | .718 | .088 | .239 | .554 | .749 | .799 | 21.7 | 13% |
| uprisings | .322 | .689 | .092 | .284 | .510 | .779 | .823 | 21.9 | 16% |
| decay | .351 | .736 | .104 | .267 | .550 | .726 | .767 | 22.3 | 18% |
| defeat reform | .298 | .719 | .138 | .306 | .483 | .754 | .802 | 23.2 | 17% |
| subsidies | .348 | .597 | .102 | .206 | .714 | .781 | .752 | 24.2 | 29% |
| all five | .293 | .577 | .243 | .167 | .788 | .767 | .666 | 23.0 | 22% |
| preset, greedy with attitudes | .343 | .727 | .100 | .278 | .506 | .723 | .823 | 23.6 | 21% |
| historical relations, attitudes | .249 | .736 | .173 | .253 | .568 | .744 | .777 | 25.0 | 26% |

(`relations` alone with plain greedy is identical to the preset: without attitudes it only steers subsidies.)

What fires, per game:
- **Uprisings:** about 5 risings per game (3.1 taken, 1.9 worn down; 7.7 garrison units lost). The most: Britain holding Spanish provinces (0.9 taken), the United Irishmen against Britain (0.6), the Ottomans in Serbia (0.4), France in Spain (0.3); the Tyroleans rarely take Bavaria from the Bavarian minor (0.31 worn down, 0 taken). Liberations: Spain 1.2, Russia 0.2, Austria 0.1 per game (1.7 partisans joining). Spain gains a little (+.03), Prussia +.05, France and Russia lose a little. With all options France occupies Spain more often and is the main victim (1.15 Guerrilla takings per game).
- **Decay:** Spain reforms in every game (round ~1); −.02 for Spain, small gains for Austria and Prussia.
- **Reform after defeat:** unlocks for Austria in nearly every game (capital lost 72, army broken 78 of 150) and for Prussia (capital 112, army 35); both reform in ~147/150. Austria .088 → .138, Prussia .239 → .306: the intended direction, the clearest middle buff. France and Russia pay for it.
- **Subsidies:** Britain pays about 80 points per game. With plain greedy (no attitudes, so all β are 0) the targets follow the "leader" by income, which is mostly the Ottomans or Russia, so the money goes to whoever borders the leader: Russia 22, Ottomans 19, Austria 12, Prussia 10, Spain 9, France 7. Net effect: Britain −.12, Russia +.16, Prussia −.03. With historical relations (all five) the money goes to Austria (27) and Russia (26): Austria .243, but Russia .788 and Prussia drops to .167.
- **Historical relations (attitudes):** Austria .100 → .173, France .343 → .249, longer games.
- **Unrest** with uprisings uses the politics block's track (Britain): revolts stay rare (1 in 150 games with all options; Britain pays 23 points per game to appease).

Reading: reform after defeat and historical relations help Austria and Prussia as meant; subsidies as built mostly help Russia, because "the leader" is measured by income, and income leaders on this preset are the edge powers. Balance pairs are left to the next agent.

**Left open:** garrisoning against uprisings is a one-unit placement on the threatened territory, which city-only recruiting usually forbids (most provinces aren't cities), so under the preset it rarely fires; marshals still keep order, and a fortify-based garrison could be added. Baseline agents (aggressive, passive, random) ignore the mechanics except where legal moves force them. Liberation counts as a conquest for the card draw (no effect with cards off).

## Europe 1805: phase 4 (naval play under the Napoleonic rules) and the treasury (2026-11-29, branch `europe`)

**Built** (`docs/europe.md`, section 2 items 3–7 and "Phase 4"):
- **Typed cargo:** `Ship.units` (`cargo` stays the total). `load` with a count takes free garrison units only (infantry first, one stays behind unless an army holds the territory); `load_units` takes a chosen mix. Landings land typed units.
- **Marshals embark:** `embark { marshal, ship }` boards the marshal's best units onto the empty, unmoved transports of `ship`'s group in a sea his territory touches (capacity 3: an army of 18 takes 6), using his march. He is `aboard` (no territory), sails with the group, can't join battles from the sea, and lands with his army (train kept). If his last transport sinks he is lost at sea (returns like a captured marshal).
- **Ship groups:** `Ship.group`; `move_group` moves the whole group with its smallest moves left, and its fleets fight as one side (one combined battle); a group with a fleet may enter a sea holding enemy fleets (escorted passage), losing its transports if its fleets lose. `join_group` and `split_ship` are free; an army's transports always stay together. `move_ship` stays (it takes the ship out of its group).
- **Landings as army battles** (battle ruleset with unit types): the cargo becomes the landing party (`ArmyBattle.landing`); the attacker's land armies within reach may join (join phase), the defender joins and retreats by the standing rules, and since the party can't retreat the battle is then fought to the end at once (no battle phase for agents). A marshal-led landing is led by the largest landed army (bonus dice, victory). `naval.landing_first_round` (off): the defenders fire a free round first. `unload` of an army transport lands the whole army; `unload_group` lands every loaded transport of the group at once.
- **Garrison cap on unload:** onto an own coast, garrison cargo lands up to the garrison room and the rest stays aboard (an unload that lands nothing is illegal); after a won landing, armies move in whole, garrison units up to the cap, extra units join the lead army up to its cap, and the rest go back aboard.
- **Treasury** (`treasury.enabled`, `treasury.cap`, 0 = none): `bank` ends placement and keeps the rest of the pool; it comes back into the pool at the seat's next turn (`turn_started.treasury`); an unspendable pool (city-only recruiting) is banked instead of lost. Everything paid from the pool (placement, reform, appease, subsidies, ships) can use it. `turn_end.treasury` and the viewer's player legend (💰) show it.
- **Events** (`docs/log-format.md`): `embarked`, `army_landed`, `marshal_lost_at_sea`, `ship_grouped`, `cargo_changed`, `landing_started`, `landing_ended`, `banked`; `battle.landing`, `unloaded.units`. Viewer, Godot `ReplayLog`, arena `features` and the arena replay test read them. The legal-action list stays short: one `join_group` per group (into its sea's first group), one `split_ship` per group.
- **Agents:**
  - greedy (`greedy_landing.rs`, stateless so MCTS rollouts play it too): a marshal on a coast embarks when the best landing (typed `preview_landing` estimate with joining armies on both sides, a third of the defender's income as growth, sea survival against the strongest enemy fleets in reach, plus the army's discounted next target from the beachhead) beats his best land target by 0.5. Marshals on the same sea's coasts plan and land together; the plan buys missing transports, and an escort (one more fleet than the enemy can bring, up to 4) first. Normal naval play leaves army transports alone. Off with `invasions=false`.
  - Banking (`util::bank_action`, used by greedy, wolf, hahn): save for a worthwhile reform the pool can't pay yet but next turn's can, or when no territory has muster room. Greedy also banks when no placement gains anything (its forage placement scores are gains).
  - MCTS move generation keeps `move_group`, `unload_group`, `embark` and `bank`; joins, splits and typed loads are left to rollouts. wolf and hahn don't use ships (they stay legal); `minor` never banks unless nothing else is legal.

**Measurements** (`runs/europe6/`; `napoleonic-europe` preset, middle length; 7 greedy: 150 games, mixed field greedy / wolf / `mcts:eval=learned,iterations=100`: 30 deals × 7 seats = 210 games; seed 61; "old" = master 80b37a7). Britain rows: games per 100 where a major power landed on a British home territory, and where one took it. `tools/landing_stats.py`, `tools/europe_stats.py`.

| run | TL | rounds | Fra | Bri | Aus | Pru | Rus | Spa | Ott | Britain attempted / taken | landings/game (won) | marshal-led (won) |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| old, 7 greedy | 14% | 22.4 | .35 | .72 | .12 | .22 | .57 | .74 | .80 | 6.7 / 5.3 | 38.3 (24.6) | 0 |
| new, greedy `invasions=false` | 11% | 21.1 | .45 | .71 | .07 | .24 | .49 | .72 | .81 | 1.3 / 0.0 | 34.5 (15.1) | 0 |
| **new, 7 greedy** | 6% | 20.6 | .58 | .72 | .09 | .18 | .43 | .67 | .83 | **26.0 / 16.0** | 28.3 (13.8) | 3.5 (3.1) |
| new + landing penalty | 9% | 19.7 | .61 | .72 | .08 | .22 | .48 | .63 | .77 | 19.3 / 12.0 | 27.1 (10.9) | 2.8 (2.5) |
| new + treasury | 7% | 20.2 | .58 | .71 | .09 | .19 | .44 | .66 | .82 | 24.7 / 14.7 | 27.6 (13.4) | 3.4 (3.1) |
| old, mixed | 20% | 22.3 | .47 | .66 | .13 | .33 | .54 | .66 | .70 | 18.6 / 11.9 | 24.3 (13.3) | 0 |
| **new, mixed** | 19% | 22.6 | .51 | .64 | .14 | .33 | .54 | .65 | .68 | **25.2 / 14.3** | 21.4 (8.2) | 2.3 (1.7) |
| new + treasury, mixed | 18% | 22.1 | .52 | .64 | .10 | .32 | .53 | .67 | .72 | 18.6 / 11.9 | 19.8 (7.5) | 2.2 (1.7) |

The "+ treasury" rows are the preset as it now stands (treasury on). Agents in the mixed field (score): old greedy .454, wolf .550, MCTS .519; new .448, .526, .551; new + treasury .450, .540, .536.

Reading:
- **Invasions of Britain** are now attempted in about a quarter of games and succeed in 12–16 per 100 (target 5–20%), mostly as marshal-led landings by France (0.14 marshal landings on Britain per game with 7 greedy). Without the landing plan (`invasions=false`) they almost vanish (1.3 / 0): the engine changes alone take the old garrison raids away (`load` no longer strips armies), and the plan puts them back as real invasions. The landing penalty trims them (19 / 12).
- **Britain's score doesn't move** (.72 → .72 with 7 greedy, .66 → .64 mixed): the invasions that succeed take a province or two (0.47 British territories per game) and Britain's own landings on the continent (19.6 a game) still pay. The earlier nerfs (unrest, subsidies) were tuned while Britain couldn't be invaded; they don't need undoing, but invasions don't fix Britain's lead either.
- **France gains most** (.35 → .58 with 7 greedy; .47 → .51 mixed): marshal landings (3.5 a game by all nations, 89% won) open a second front for it, and its fleets now escort them. Russia (.57 → .43) and Prussia lose. Games get a little shorter (TL 14% → 6%, 22.4 → 20.6 rounds) with 7 greedy; the mixed field is unchanged (20% → 19%).
- **Trade raids** stay small: others hold Britain's zones 0.5–1 turn per game; Britain's Channel turns fall 20.9 → 16.9 (7 greedy) as French fleets escort invasions.
- **Treasury:** greedy banks rarely (1.3 times a game; Britain 17 points a game, when its island placements gain nothing under forage limits); in the mixed field 6 banks a game (Britain 25, Spain 4 points), mostly MCTS. No effect on game length (TL 6% → 7%, mixed 19% → 18%) or balance beyond noise. On in the preset (no cap: muster room already limits how much can be placed in one turn).
- **Marshals lost at sea:** 0.1 a game with greedy, 0.6 in the mixed field (MCTS embarks without escorts).

**Open:** greedy embarks from seas with no enemy fleet only (the Channel usually holds British fleets, so France sails from the North Sea or after a sea battle); the follow-up value uses current ownership; MCTS doesn't join groups (so its armies sail without escorts); wolf and hahn don't use ships at all.

## Europe 1805: balance round (2026-12-01, branch `balance`)

The user's balance decisions (`plan.md`, "Balance round"): lift Austria and Prussia by **pairs** (each nerf to an edge or strong nation with a buff to the middle), scale province values, a defence bonus for Switzerland, decide the phase 5b options, keep difficulty frozen. Options and data: `docs/europe.md`, "Balance round".

**Built:** `scenario_rules.fortresses` (walls), `scenario_rules.income_scale` (province points, carried remainder), `nations.treaties` (peace pairs through a round), subsidy leader by VP; the setup line logs `fortresses`, `income_scale`/`province_points`/`home_points` and `politics.treaties` (`docs/log-format.md`; no new events, viewer and Godot replays unchanged). Tests: `crates/engine/tests/balance.rs` (walls take hits first and aren't reported, home-only walls, previews; scaled income and carry; treaties legal and lapsing; random games), and the older tests now start from the old state where they test one option. Tools: `runs/balance/run.sh FIELD NAME RULES` (fields: `g` 7 greedy, 600 games, seed 71; `a` 7 × `greedy:personality=neutral`, so historical relations act through attitudes, 600 games; `m` greedy / wolf / `mcts:eval=learned,iterations=100`, 60 deals = 420 games, seed 72), `runs/balance/table.py`, `tools/conquest_flow.py` (territories taken per game, taker × loser, rounds 1–5 too; eliminations; victory cities at the end). Data variants were tried as maps written from the scenario before being put in `tools/mapbuild/naval_maps.py`.

**Diagnosis at the start** (master, 7 greedy): Austria eliminated in 94% of games (mean round 7), Prussia in 86% (round 9.6). In rounds 1–5 Austria and Prussia took 2.6 / 3.7 territories from each other, Russia 4.4 from Prussia and 2.6 from Austria, France 2.2–2.6 from each. The Ottomans took 17.9 territories a game from Russia and won 49% of games by sudden death (they ended holding Moscow, St Petersburg, Warsaw, Vienna and Berlin in over half of them).

**Phase 5b options on phase 4** (one at a time, 600 games):

| run | Fra | Bri | Aus | Pru | Rus | Spa | Ott |
|---|---|---|---|---|---|---|---|
| preset (master), 7 greedy | .57 | .72 | .09 | .20 | .47 | .63 | .81 |
| reform after defeat | .57 | .71 | .13 | .24 | .43 | .63 | .79 |
| uprisings | .59 | .67 | .09 | .20 | .46 | .70 | .80 |
| Spain's decay (1 for 4) | .54 | .74 | .10 | .21 | .45 | .65 | .82 |
| subsidies (leader by VP) | .52 | .62 | .10 | .17 | .49 | .75 | .85 |
| scaled income (5) | .56 | .74 | .08 | .19 | .53 | .63 | .77 |
| fortresses (first set: + Silesia, Pomerania) | .45 | .73 | .18 | .49 | .41 | .53 | .73 |
| preset, greedy with attitudes | .56 | .72 | .09 | .23 | .41 | .64 | .85 |
| historical relations (attitudes) | .40 | .74 | .15 | .24 | .49 | .67 | .82 |

Subsidies by VP still went to whoever had the longest front with the leader (Ottomans 13–21, Russia, Austria, Spain points a game) until historical relations steered them (then Austria ~50, Russia ~20).

**The pairs** (7 greedy, cumulative from fortresses on; each row adds to the one above unless noted; Δ in the Austria/Prussia columns is the buff's effect):

| # | nerf (edge or strong nation) | buff (middle) | Fra | Bri | Aus | Pru | Rus | Spa | Ott | TL |
|---|---|---|---|---|---|---|---|---|---|---|
| 0 | (start) | | .57 | .72 | .09 | .20 | .47 | .63 | .81 | 10% |
| 1 | the Alps (Switzerland, walls 3): France | fortress lines in Bohemia, Hungary, Saxony, Silesia, Pomerania | .45 | .73 | .18 | .49 | .41 | .53 | .73 | 34% |
| 2a | Ottoman decay 2 for 8 | | .37 | .76 | .21 | .50 | .47 | .54 | .67 | 42% |
| 2b | | reform after defeat (alone on 1) | .40 | .72 | .25 | .59 | .33 | .52 | .70 | 39% |
| 3 | Ottoman decay + Balkan resistance, Britain's unrest, Spain's guerrillas (uprisings); Pomerania fortress dropped | treaties: Austria at peace with Prussia, Russia, Ottomans (6) | .19 | .66 | .41 | .44 | .37 | .68 | .74 | 42% |
| 4 | | + reform after defeat | .14 | .64 | .50 | .54 | .35 | .68 | .65 | 44% |
| 5 | (France collapses: everyone hits it) | France: Vauban fortresses (Metz/Strasbourg, Lille), France–Spain peace (6) | .22 | .64 | .47 | .55 | .33 | .70 | .60 | 47% |
| 6 | | France–Prussia peace (6); France–Spain 12; Austria–Ottomans 4 | .32 | .65 | .37 | .58 | .32 | .74 | .53 | 52% |
| 7 | Prussia: Silesia fortress dropped; partisans join 1/4 (Spain) | Austria–Russia peace kept | .36 | .64 | .40 | .44 | .35 | .75 | .56 | 50% |
| 8 | Britain: subsidies | historical relations (subsidies to Austria, Russia) | .40 | .48 | .56 | .48 | .37 | .77 | .44 | 51% |
| 9 | Spain: decay 3 for 15; France–Spain 6 | | .43 | .52 | .60 | .53 | .41 | .52 | .49 | 42% |
| 10 | (scaled income 5 added; user decision) | | .46 | .52 | .60 | .48 | .31 | .56 | .58 | 37% |
| 11 | Ottomans: decay 2 for 10 | Russia: Treaty of Potsdam (Prussia–Russia, 6) | .42 | .50 | .53 | .57 | .51 | .55 | .43 | 32% |
| 12 | France–Spain 4 (**the preset**) | | **.40** | **.51** | **.54** | **.58** | **.52** | **.52** | **.43** | 32% |

Other variants tried: Ottoman decay 1 for 5 (Ott .71), 3 for 12 (Ott .20–.24 with greedy: too strong); treaties among all of Britain, Austria, Prussia, Russia (6 rounds: Prussia .70, France .23); Austria-only treaties at 8 rounds (Aus .47, France .19); Spain's decay 2 for 12 (Spa .69); 3 for 18 (no change from 3 for 15); Alps walls 2 (no change); extra relations (Prussia–Russia friendly, Britain wary of Spain: no change).

**The preset, final check** (`runs/balance/{g,a,m}-final`):

| field | TL | rounds | Fra | Bri | Aus | Pru | Rus | Spa | Ott |
|---|---|---|---|---|---|---|---|---|---|
| 7 greedy (600) | 32% | 25.6 | .403 | .506 | .540 | .583 | .519 | .516 | .434 |
| 7 greedy with attitudes (600) | 46% | 26.5 | .344 | .458 | .475 | .611 | .362 | .639 | .613 |
| mixed (420) | 40% | 26.7 | .563 | .481 | .490 | .546 | .586 | .500 | .334 |
| *before:* 7 greedy | 10% | 20.2 | .572 | .723 | .094 | .201 | .474 | .627 | .809 |
| *before:* mixed (210) | 21% | 23.2 | .513 | .654 | .116 | .356 | .494 | .656 | .711 |

- Every major is inside 0.35–0.65 with 7 greedy; with attitudes France is .344 (just under); in the mixed field the Ottomans are .334 (just under). Austria and Prussia are now at or above even in every field. Agent scores in the mixed field: wolf .63, MCTS .48, greedy .43 (before .52 / .56 / .45): wolf gains most from the longer, more defensive games.
- What fires (7 greedy, per game): Britain subsidises Austria 49 and Russia 22 points; Austria makes its reform after defeat in every game, Prussia in 89%; the Ottomans make both reforms (decay in 80%); **Spain makes its decay reform in only 10% of games** (15 is more than two turns' income), so Spain plays the game at −3; risings 1.8 Ottoman provinces taken by the Serbs, Spanish guerrillas against France 1.0 and against Austria 0.6.
- Costs: games are longer (turn limit 10% → 32% with greedy, 21% → 40% mixed), minors survive less (3.9 → 2.5 of 8; Switzerland still falls in 99% of games despite the Alps, now usually after costly attacks), and Britain is invaded more (12% → 28% of games), since it no longer leads.
- The scaled income alone barely moves balance (Russia +.05, Ottomans −.03 on master); it shortens games when the fortresses lengthen them.

**Open questions:**
1. Spain's decay at 3 for 15 is in effect permanent: keep it as a permanent "Bourbon decay" (a simpler rule), or lower the cost (2 for 10 gave Spain .69)?
2. The treaties carry much of the balance (France–Prussia and Prussia–Russia peace are what keep France and Russia afloat). Should treaties be breakable (at a price: unrest, relations) for human players?
3. Games run longer (a third to almost half reach round 30). Lower the middle length to 8 VP, or accept it?
4. The attitudes field still has Russia low (.36) and Spain/Ottomans higher (.64/.61); the mixed field has the Ottomans at .33. Fine-tune with the Ottoman decay cost (2 for 10 to 3 for 12 swings the Ottomans .43 → .20 with greedy: very sensitive)?
5. Switzerland is still taken in almost every game: more walls, or a neutrality guarantee (diplomacy) later?

## Europe 1805: diplomacy round (2026-12-02, branch `diplomacy`)

The user's diplomacy round (`plan.md`, "Diplomacy round"); rules and agent rules in `docs/europe.md`, "Diplomacy". Runs: `runs/diplomacy/run.sh FIELD NAME RULES` (`g` 7 greedy, seed 71, 600 games unless noted 300; `m` greedy / wolf / `mcts:eval=learned,iterations=100`, 30 deals = 210 games, seed 72), `runs/diplomacy/table.py`, `tools/diplomacy_stats.py LOGDIR` (offers by deal, accepted pairs, payments, breaks by breaker and victim, subsidies by payer and pair, unrest rises, passive rises, appeasement, revolts, marches through). `base` = master 30b778b (the balance preset); mean placement score per nation (0 last, 1 first).

**Option by option** (7 greedy; the agent rules changed between batches, the latest version of each row):

| run | games | TL | rounds | Fra | Bri | Aus | Pru | Rus | Spa | Ott |
|---|---|---|---|---|---|---|---|---|---|---|
| base | 600 | 32% | 25.6 | .403 | .506 | .540 | .583 | .519 | .516 | .434 |
| passive unrest | 600 | 31% | 25.0 | .420 | .551 | .478 | .612 | .494 | .505 | .440 |
| general subsidies, first agent rule (any power exposed by sea pays) | 600 | 30% | 25.1 | .488 | .513 | .669 | .532 | .483 | .514 | .299 |
| general subsidies + passive, final rule (no land war of its own) | 300 | 31% | 25.5 | .445 | .509 | .571 | .521 | .507 | .539 | .408 |
| breakable, first break rule | 600 | 24% | 24.0 | .599 | .613 | .408 | .189 | .584 | .521 | .586 |
| breakable, gain > 2 × cost incl. counterattack | 600 | 33% | 25.3 | .432 | .590 | .550 | .558 | .304 | .480 | .586 |
| breakable, final (also 1.3× stronger, not against a power fighting the leader) | 300 | 34% | 25.3 | .418 | .551 | .463 | .598 | .507 | .505 | .458 |
| diplomacy, trade +2 (no partner limit at first) | 600 | 71% | 29.3 | .450 | .453 | .700 | .580 | .621 | .557 | .139 |
| diplomacy, trade +2, ≤ 2 partners, one quiet flank | 600 | 62% | 28.4 | .419 | .525 | .716 | .491 | .648 | .595 | .106 |
| diplomacy, trade +1, ≤ 1 partner | 300 | 63% | 28.5 | .542 | .431 | .556 | .543 | .509 | .629 | .289 |
| diplomacy, no trade | 300 | 47% | 27.0 | .455 | .485 | .472 | .625 | .523 | .523 | .417 |
| all four, trade +1 ≤ 1 | 300 | 61% | 28.5 | .611 | .374 | .572 | .539 | .496 | .634 | .273 |

**Before / after (the preset: all four, no trade):**

| run | TL | rounds | Fra | Bri | Aus | Pru | Rus | Spa | Ott |
|---|---|---|---|---|---|---|---|---|---|
| base, 7 greedy | 32% | 25.6 | .403 | .506 | .540 | .583 | .519 | .516 | .434 |
| **preset, 7 greedy** | 52% | 27.6 | .504 | .419 | .543 | .573 | .573 | .525 | .364 |
| base, mixed | 38% | 26.7 | .567 | .471 | .478 | .552 | .602 | .518 | .311 |
| **preset, mixed** | 73% | 29.4 | .560 | .394 | .572 | .622 | .531 | .506 | .314 |

Per game with the preset (7 greedy / mixed): offers 9.9 / 9.0 (peace 7.2 / 6.6, access 2.7 / 2.3, every one accepted: proposers only offer what the public acceptance rule takes), payments with offers 8.0 / 7.3 points in all; the commonest deals France–Spain, France–Austria, Prussia–Russia and Austria–Prussia peace. Treaties broken 0.09 / 0.04 (Prussia, France, Russia break most; Austria is the commonest victim). Subsidies: Britain 87 / 85 a game (base 75 / 67), mostly to Austria (59) and Russia (18); the other majors pay about 3 in all. Britain's unrest rises 35 / 36 a game (base 29), passive rises 0.1 / 1.9, appeasement 29 / 28, revolts 0.09 / 0.30 a game (base 0.03 / 0.19). Marches through access: about 1.6 / 0.8 a game.

**Findings:**
- **Trade** is what broke the balance: +2 income a turn for both partners, between friends only, meant +4 to +6 a turn for the friendly blocs (Austria, Russia, Britain, France–Spain) and nothing for the Ottomans, who are friends with no one in 1805 (.11–.14). Every treaty also keeps the pair at peace, so trade doubled the time-limit games. Smaller trade (+1, one partner) still left the Ottomans at .27–.29; without trade they are back to .36–.42.
- **Peace treaties lengthen games**: with seven or so peace offers a game, half the greedy games and three quarters of the mixed ones reach round 30 (a third before). The "one quiet flank" discount (each further peace treaty is worth 2 less) cut peace offers from 10–12 to 7 a game, but not the long games.
- **Breaking:** the first rules broke 2–3 treaties a game, Russia against Prussia most, and the breaker usually lost by it (Prussia .19, then Russia .30): the counterattack and the loss of a quiet flank cost more than the provinces won. The final rule breaks rarely (0.04–0.09 a game), which is what "only when the gain clearly beats the cost" asked for; breaking is mostly a human option with a known price.
- **Passive unrest** barely bites with these agents: Britain pays a subsidy to a power fighting France almost every turn when France leads, so passive turns are rare with greedy (0.1 a game) and more common in the mixed field (1.9). Britain loses about .09 with the preset (.42 / .39), from the extra unrest and higher subsidies, within the target.
- **General subsidies** with the first agent rule (any power exposed to the leader by sea pays) had the Ottomans and Spain paying France's enemies and lifted Austria to .67; now only a power without a land war of its own (or with a passive rival) pays, and the others pay about 3 points a game.

**Open questions:**
1. Long games: accept 50–70% time-limit games with diplomacy, or shorten treaties (`offer_rounds` 3 changed little), or make peace offers rarer still?
2. Trade: keep it off in the preset, or give it a different shape (less than +1, only with a sea route, or not implying peace)?
3. Every offer is accepted (proposers predict the public rule): fine for AIs, but a human will see only good offers from AIs; should AIs sometimes try their luck?
4. The quiet unrest tracks' rebel seats (France → Guerrillas, Austria/Ottomans → Serbs, Prussia → Tyroleans, Russia/Spain → Radicals) are stand-ins; they only matter after repeated breaks.
5. Military access is pass-through only (two marches, no stop): enough, or should armies be able to stand in a partner's land (with supply rules)?


## Europe 1805: long games, offer risk, standing access (2026-12-03, branch `diplomacy2`)

The user's second diplomacy round; rules in `docs/europe.md`, "Standing access, offer risk, long games". Runs: `runs/diplomacy2/run.sh FIELD NAME RULES` (`g` 7 greedy, 600 games, seed 71; `m` greedy / wolf / `mcts:eval=learned,iterations=100`, 210 games, seed 72), `runs/diplomacy2/table.py`, `tools/longgame_stats.py LOGDIR [--at 30]` (conquests per round, treaty coverage of major borders, idle armies, VP at round 30, landings on Britain and Channel fleets, naval by nation and agent, offers by VP leader, standing access). `preset` = master 97d9014 (the diplomacy round's preset). Mean placement score per nation, TL = share of games ending at the round limit (30).

**Why games run long.** It is not a frozen front: conquests stay at about 8.5 a round from round 5 to 30, and idle armies at a front are 8–12% (greedy). At round 30 in the games still running (334 of 600) the leader has 6.1 VP of the 9 needed (gap 2.9; second 3.7), and 5.4 majors are alive. Two causes:
- **Peace offers slow conquest.** About 30% of major-major borders are under a treaty after round 5 (66% in rounds 1–5, the starting treaties). Without offers major-on-major conquests rise from ~9 to ~11.5 a round and TL falls from 52% to 30% (mixed 73% → 44%). The VP leader is rarely in a deal (1.4 accepted a game, never at 7+ VP), so it is not "everyone appeases the leader"; it is that everyone else's wars stop.
- **9 of 16 VP is a high bar** at this pace: with a limit of 60 rounds only 6% of greedy games time out, but the mean length is 34.5 rounds (median 32); of the games running at round 30, the round-30 leader won 182 of 313. Mixed fields need ~39 rounds (median), because MCTS idles (71% of its armies, 27% at a front) and bought ~15 transports a seat-game for 2 landings and 0.36 marshals lost at sea.
- **Britain** is invaded in 44% of greedy games (landing attempted in 65%); British fleets hold the Channel at 41% of round ends. Britain scores ~.42 and never wins, but survives most games; it is not what stalls them.

| run (master preset unless noted) | TL | rounds | Fra | Bri | Aus | Pru | Rus | Spa | Ott |
|---|---|---|---|---|---|---|---|---|---|
| g preset | 52% | 27.6 | .504 | .419 | .543 | .573 | .573 | .525 | .364 |
| g max_rounds 45 | 20% | 32.7 | .500 | .459 | .542 | .550 | .555 | .526 | .368 |
| g max_rounds 60 | 6% | 34.5 | .499 | .468 | .533 | .550 | .554 | .526 | .370 |
| g no offers | 30% | 25.3 | .447 | .514 | .557 | .544 | .486 | .547 | .406 |
| g no offers, 60 rounds | 1% | 28.1 | .452 | .534 | .554 | .519 | .485 | .547 | .409 |
| g no diplomacy options | 28% | 24.5 | .417 | .605 | .444 | .603 | .494 | .476 | .461 |
| g no starting treaties | 26% | 24.3 | .633 | .537 | .579 | .263 | .553 | .391 | .544 |
| g victory_vp 8 | 34% | 25.1 | .516 | .424 | .517 | .599 | .562 | .529 | .352 |
| m preset | 73% | 29.4 | .560 | .394 | .572 | .622 | .531 | .506 | .314 |
| m max_rounds 45 | 37% | 37.3 | .542 | .448 | .592 | .587 | .510 | .494 | .327 |
| m max_rounds 60 | 19% | 41.4 | .540 | .468 | .584 | .576 | .517 | .492 | .321 |
| m no offers | 44% | 27.0 | .553 | .469 | .555 | .567 | .500 | .520 | .337 |
| m victory_vp 8 | 52% | 27.5 | .567 | .380 | .567 | .637 | .540 | .494 | .313 |

**Agent fixes** (`fix1`): neighbours at peace through the next round are neither threat nor target (greedy's threat and borders, greedy's and wolf/hahn's march targets), and MCTS keeps only the naval moves greedy would consider. `fix2` adds the hopeful offers (Part 2) at one turn in four, `fix4` = the final branch (fix2 + standing access in the preset). Tried and dropped: peace losing value over the last 10 rounds (no change: TL 44% either way).

| run | TL | rounds | Fra | Bri | Aus | Pru | Rus | Spa | Ott |
|---|---|---|---|---|---|---|---|---|---|
| g preset (before) | 52% | 27.6 | .504 | .419 | .543 | .573 | .573 | .525 | .364 |
| g fix1 (agent fixes) | 43% | 26.7 | .515 | .404 | .572 | .632 | .494 | .422 | .462 |
| g fix1 + standing access | 46% | 26.7 | .523 | .397 | .571 | .632 | .484 | .428 | .466 |
| g notreatyaware (final minus treaty-aware targets) | 54% | 27.8 | .508 | .414 | .569 | .568 | .547 | .530 | .363 |
| **g final (fix4)** | **44%** | **26.7** | .537 | .393 | .554 | .626 | .488 | .448 | .454 |
| m preset (before) | 73% | 29.4 | .560 | .394 | .572 | .622 | .531 | .506 | .314 |
| m fix1 | 79% | 29.8 | .517 | .379 | .592 | .579 | .552 | .491 | .390 |
| m fix1 + standing access | 78% | 30.0 | .529 | .379 | .637 | .546 | .564 | .456 | .390 |
| m notreatyaware | 80% | 29.8 | .569 | .379 | .652 | .605 | .502 | .507 | .286 |
| **m final (fix4)** | **81%** | **29.9** | .548 | .360 | .633 | .548 | .527 | .470 | .414 |

- Treaty-aware targets lift the Ottomans (.36 → .45 greedy, .29 → .41 mixed) and cut greedy TL by 10 points (54% → 44%); armies leave quiet borders.
- The MCTS naval filter: transports 14.7 → 2.1 a seat-game, marshals lost at sea 0.36 → 0; MCTS place score .512 → .584, wins 4 → 11 of 210 (wolf 35 → 11, greedy 18 → 17). But MCTS idles more (78% of armies, 22% at a front) and the mixed TL rose (73% → 81%): MCTS was the one making landings happen in the mixed field (Britain invaded in 29% → 26% of mixed games; British fleets hold the Channel 57% → 71%).
- In the greedy field Britain is invaded more (landing attempted in 80% of games, won 58%; Britain .42 → .39): a treaty-aware Prussia and Austria have spare armies.
- Hopeful offers (first version, every other turn, margin 1.5): refused offers 0 → 13 a game, too many; at one turn in four with a gain of 2 required: 0.4 refused a game of ~10 offers. None go to human seats (tested).

**Standing access** (final preset, greedy): 8.75 stays a game (Austria 2.0, Prussia 1.6, Russia 1.7, France 1.3, Ottomans 1.4, Spain 0.8, Britain 0.01), 1.14 expulsions a game (0.03 disbanded), overstay turns 0.01 a game. Mixed: 4.7 stays (wolf never stays). Scores move by ≤ .02 (greedy) and ≤ .05 (mixed, Austria .592 → .637). The overstay costs are a deterrent the agents respect rather than a cost they pay; they may matter more for humans.

**Recommendations (rule changes, not made):** the cheapest cure for long games is `scenario_rules.victory_vp: 8` (an existing option: TL 52% → 34% greedy, 73% → 52% mixed, scores within .03 except Austria −.03) or a longer limit with the seasons work (45 rounds: TL 20% / 37%). Everything else stays an agent question: MCTS idling in the late game is the main reason mixed games are longer.

## Europe 1805: battle rules (2026-12-05, branch `battles`)

The user's battle-rules round (is defence too strong? should garrisons fight battles?); rules in `docs/europe.md`, "Battle rules". Runs: `runs/battles/run.sh FIELD NAME RULES` (`g` 7 greedy, 600 games, seed 71; `m` greedy / wolf / `mcts:eval=learned,iterations=100`, 210 games, seed 72; `ARENA` and `GREEDY` pick the binary and greedy spec), batches `runs/battles/batch*.sh`, tables from `tools/battle_stats.py RUN...`. `preset` = master 4bbccdd (the diplomacy2 preset). Columns: TL = share of games at the 30-round limit; rounds = mean length; VP@n = the leader's VP at the end of round n (games still running); conq/round = conquests per round; nation columns = mean placement score ± standard error. Battle table: engagements by kind (army = marching army; garrison = `attack`/`blitz`), attacker win rate, attacker/defender loss ratio, rounds per engagement; retreats per game (attacker / defender); landings per game; games with a landing on Britain's home provinces attempted / won; share of round ends where only British fleets hold the Channel.

**Diagnosis.** In the preset, army battles are not defender-favoured (attackers win 85% and lose 0.69 units per defender unit with 7 greedy, 73% / 1.01 in the mixed field), and garrison skirmishes are won 83% of the time. The long games come from diplomacy and the VP bar (`diplomacy2`), not from the battle odds: making attacks stronger (1, 2) shortens games but mostly reshuffles nations.

### Experiment 1: infantry attack 2 (`units.infantry_attack`, `units.supported_attack`)

| run | games | TL | rounds | VP@10 | VP@20 | VP@30 | conq/round | Fra | Bri | Aus | Pru | Rus | Spa | Ott |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| g preset | 600 | 44%±2% | 26.7±0.2 | 4.72 | 5.71 | 6.20±0.09 | 8.25 | .537±.013 | .393±.007 | .554±.013 | .626±.014 | .488±.015 | .447±.013 | .455±.015 |
| g inf 2 (support 2) | 600 | 40%±2% | 25.9±0.2 | 4.91 | 5.93 | 6.13±0.09 | 8.33 | .636±.011 | .341±.008 | .557±.013 | .710±.013 | .556±.014 | .469±.012 | .233±.013 |
| g inf 2, support 3 | 600 | 36%±2% | 25.2±0.2 | 4.97 | 6.07 | 6.25±0.10 | 8.32 | .642±.011 | .342±.008 | .549±.013 | .721±.013 | .537±.014 | .463±.012 | .246±.013 |
| m preset | 210 | 81%±3% | 29.9±0.2 | 4.14 | 5.02 | 5.56±0.10 | 6.09 | .548±.024 | .360±.011 | .633±.024 | .548±.024 | .527±.024 | .470±.021 | .414±.024 |
| m inf 2 | 210 | 59%±3% | 28.2±0.3 | 4.28 | 5.40 | 5.74±0.13 | 8.34 | .448±.023 | .435±.011 | .559±.024 | .496±.023 | .570±.026 | .513±.022 | .479±.027 |
| m inf 2, support 3 | 210 | 61%±3% | 28.5±0.3 | 4.30 | 5.38 | 5.76±0.13 | 8.40 | .453±.024 | .417±.013 | .600±.023 | .522±.023 | .570±.024 | .477±.023 | .461±.026 |

| run | army: n/game, att win, loss ratio, rounds | garrison: n/game, att win, ratio, rounds | att / def retreats | landings/game | Britain tried / won | Channel British |
|---|---|---|---|---|---|---|
| g preset | 78.0, 85%, 0.69, 1.7 | 168.1, 83%, 1.05, 1.0 | 8.8 / 4.5 | 29.4 (51% won) | 79% / 57% | 24% |
| g inf 2 | 75.6, 84%, 0.67, 1.7 | 138.7, 96%, 0.56, 1.0 | 9.1 / 4.9 | 33.1 (57% won) | 84% / 74% | 27% |
| g inf 2, support 3 | 74.4, 84%, 0.66, 1.7 | 135.1, 95%, 0.56, 1.0 | 9.3 / 4.4 | 32.4 (58% won) | 83% / 72% | 26% |
| m preset | 83.6, 73%, 1.01, 1.9 | 158.6, 72%, 1.27, 1.0 | 19.0 / 6.2 | 14.8 (37% won) | 35% / 26% | 71% |
| m inf 2 | 83.1, 80%, 0.75, 1.6 | 192.2, 84%, 0.74, 1.0 | 12.3 / 5.3 | 13.7 (53% won) | 28% / 19% | 76% |

Shorter games (−4 points TL with greedy, −22 mixed) and more even scores in the mixed field, but with 7 greedy the Ottomans collapse (.455 → .233: infantry-heavy neighbours attacking them gain most) and Prussia and France rise past .63. A support bonus (3 with artillery) adds nothing measurable. **Not adopted.**

### Experiment 2: the marshal die (`units.marshal_die`)

| run | games | TL | rounds | VP@10 | VP@20 | VP@30 | conq/round | Fra | Bri | Aus | Pru | Rus | Spa | Ott |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| g marshal die | 600 | 37%±2% | 25.5±0.2 | 5.08 | 5.85 | 6.28±0.09 | 8.25 | .552±.012 | .407±.008 | .514±.013 | .686±.013 | .572±.015 | .472±.012 | .297±.014 |
| g inf 2 + marshal die | 600 | 38%±2% | 25.3±0.2 | 4.95 | 5.97 | 6.22±0.09 | 8.48 | .637±.012 | .341±.008 | .576±.013 | .739±.012 | .507±.014 | .446±.012 | .254±.013 |
| m marshal die | 210 | 74%±3% | 29.5±0.2 | 4.21 | 5.18 | 5.83±0.11 | 6.54 | .492±.025 | .375±.012 | .595±.024 | .610±.023 | .528±.025 | .465±.021 | .436±.025 |
| m inf 2 + marshal die | 210 | 61%±3% | 28.4±0.3 | 4.54 | 5.56 | 6.01±0.13 | 8.57 | .421±.023 | .414±.011 | .580±.024 | .487±.023 | .580±.025 | .522±.023 | .495±.026 |

Battle statistics barely move (army battles g 85% / 0.69 → 85% / 0.69; defender retreats 4.5 → 3.1, as a defending marshal holds better), TL −7 points (g) / −7 (m), but the Ottomans fall again (.297 with 7 greedy: the marshal-rich Austrians and Russians gain). Combined with (1) it is no better than (1) alone. **Not adopted.**

### Experiment 3: garrison battles (`battles.garrison`) — adopted

`garr` = the rule with the earlier greedy (Risk-table counts for garrison attacks); `garr2` = with greedy's typed garrison-battle estimate (`greedy:garrison_odds`, now its default; head to head under garrison battles it scores .597±.009 against .427±.008 for the count-odds greedy, 60 deals × 7 seats, seed 73). The final binary plays the same games as `garr2` under the plain preset (checked), so **`garr2` is the final preset**.

| run | games | TL | rounds | VP@10 | VP@20 | VP@30 | conq/round | Fra | Bri | Aus | Pru | Rus | Spa | Ott |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| g preset | 600 | 44%±2% | 26.7±0.2 | 4.72 | 5.71 | 6.20±0.09 | 8.25 | .537±.013 | .393±.007 | .554±.013 | .626±.014 | .488±.015 | .447±.013 | .455±.015 |
| g garr (count odds) | 600 | 18%±2% | 22.2±0.2 | 5.11 | 6.40 | 6.36±0.14 | 6.27 | .429±.013 | .466±.007 | .438±.013 | .657±.014 | .489±.016 | .503±.013 | .517±.015 |
| **g garr2** | 600 | 32%±2% | 25.3±0.2 | 4.77 | 6.04 | 6.51±0.10 | 4.70 | .615±.012 | .347±.009 | .581±.013 | .623±.014 | .439±.015 | .384±.013 | .511±.014 |
| g garr2 + marshal die | 600 | 26%±2% | 23.5±0.3 | 5.33 | 6.19 | 6.60±0.11 | 4.77 | .616±.012 | .338±.008 | .567±.013 | .708±.013 | .560±.014 | .459±.012 | .252±.013 |
| g garr2 + inf 2 | 600 | 24%±2% | 23.5±0.3 | 5.11 | 6.26 | 6.56±0.11 | 7.97 | .608±.012 | .338±.009 | .497±.013 | .703±.013 | .495±.015 | .486±.012 | .373±.015 |
| m preset | 210 | 81%±3% | 29.9±0.2 | 4.14 | 5.02 | 5.56±0.10 | 6.09 | .548±.024 | .360±.011 | .633±.024 | .548±.024 | .527±.024 | .470±.021 | .414±.024 |
| m garr (count odds) | 210 | 31%±3% | 25.5±0.4 | 4.50 | 5.81 | 6.66±0.18 | 4.12 | .458±.025 | .433±.012 | .549±.027 | .551±.025 | .571±.023 | .556±.021 | .382±.021 |
| **m garr2** | 210 | 57%±3% | 28.1±0.3 | 4.22 | 5.57 | 6.16±0.14 | 3.24 | .573±.023 | .356±.011 | .598±.026 | .582±.024 | .490±.024 | .520±.021 | .382±.023 |
| m garr2 + marshal die | 210 | 48%±3% | 27.0±0.4 | 4.43 | 5.90 | 6.04±0.13 | 3.64 | .569±.023 | .390±.011 | .569±.027 | .600±.025 | .494±.024 | .535±.021 | .344±.020 |
| m garr2 + inf 2 | 210 | 42%±3% | 25.9±0.4 | 4.65 | 5.95 | 6.39±0.14 | 6.08 | .434±.025 | .413±.009 | .516±.026 | .575±.025 | .545±.025 | .560±.021 | .457±.023 |

| run | army: n/game, att win, loss ratio, rounds | garrison: n/game, att win, ratio, rounds | att / def retreats | landings/game | Britain tried / won | Channel British |
|---|---|---|---|---|---|---|
| g preset | 78.0, 85%, 0.69, 1.7 | 168.1, 83%, 1.05, 1.0 | 8.8 / 4.5 | 29.4 (51% won) | 79% / 57% | 24% |
| g garr | 54.2, 85%, 0.72, 1.8 | 140.7, 58%, 1.64, 1.9 | 54.8 / 8.7 | 24.7 (50% won) | 71% / 51% | 30% |
| **g garr2** | 74.4, 80%, 0.76, 1.9 | 49.5, 89%, 0.81, 2.2 | 17.6 / 7.9 | 35.1 (42% won) | 84% / 70% | 23% |
| g garr2 + marshal die | 74.5, 80%, 0.75, 1.7 | 44.1, 88%, 0.88, 2.1 | 15.4 / 5.1 | 33.2 (39% won) | 83% / 68% | 28% |
| g garr2 + inf 2 | 50.6, 80%, 0.71, 1.7 | 142.1, 91%, 0.62, 1.9 | 13.5 / 8.4 | 31.0 (59% won) | 86% / 74% | 24% |
| m preset | 83.6, 73%, 1.01, 1.9 | 158.6, 72%, 1.27, 1.0 | 19.0 / 6.2 | 14.8 (37% won) | 35% / 26% | 71% |
| m garr | 55.5, 70%, 1.12, 1.9 | 149.4, 40%, 2.05, 1.8 | 73.4 / 9.1 | 12.0 (37% won) | 27% / 19% | 71% |
| **m garr2** | 64.4, 64%, 1.16, 1.9 | 90.3, 47%, 1.68, 1.9 | 52.4 / 8.1 | 17.6 (30% won) | 35% / 27% | 73% |
| m garr2 + marshal die | 68.9, 66%, 1.08, 1.7 | 95.3, 48%, 1.66, 1.9 | 50.6 / 5.9 | 16.9 (31% won) | 33% / 23% | 75% |
| m garr2 + inf 2 | 54.9, 75%, 0.84, 1.7 | 157.6, 69%, 0.91, 1.8 | 36.4 / 9.4 | 14.7 (47% won) | 30% / 22% | 69% |

Mixed field, place score by agent: preset greedy .420±.013 / wolf .537±.016 / MCTS .584±.015; garr2 greedy .493±.013 / wolf .389±.016 / MCTS .622±.016 (wolf, which judges attacks by counts, presses hopeless garrison battles: the 47% garrison win rate and 52 attacker retreats a game are mostly its).

Findings:
- Garrison battles shorten games clearly: TL 44% → 32% (7 greedy), 81% → 57% (mixed), and the leader's VP at round 30 rises (6.20 → 6.51, 5.56 → 6.16). This comes despite fewer conquests a round (8.25 → 4.70): far fewer garrison attacks (168 → 50 a game), each worth more. The skirmish let a garrison chip at a border repeatedly every turn; a garrison battle commits every free unit, invites joiners on both sides and ends the garrison's turn when it fails, so fronts no longer trade provinces back and forth.
- With count odds greedy over-attacks (58% wins, 55 retreats a game) and games got shorter still (18% TL) but France fell to .43; the typed estimate fixes that (89% wins, 18 retreats) at no speed cost (single-thread ms/game with 7 greedy: preset 151, garr2 144, thanks to a count-odds prefilter at P 0.4 before the typed estimate).
- Balance in the final preset (7 greedy): every nation within .35–.65 except Britain at .347±.009 (preset .393) and France at .615 (.537). Spain fell to .384. Mixed field all within .356–.598. Britain is invaded a bit more often by greedy (70% of games, was 57%), as before only 27% in the mixed field.
- On top of garrison battles, (1) and (2) shorten games further (24–26% TL greedy, 42–48% mixed) but again sink the Ottomans in the greedy field (.252 with the marshal die) or lift Prussia past .70; infantry attack 2 with garrison battles is the most even mixed field measured (.413–.575) and the shortest; a candidate for playtests, not adopted on the greedy imbalance.

### Experiment 4: one naval unit type (`naval.squadrons`)

| run | games | TL | rounds | VP@10 | VP@20 | VP@30 | conq/round | Fra | Bri | Aus | Pru | Rus | Spa | Ott |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| g preset | 600 | 44%±2% | 26.7±0.2 | 4.72 | 5.71 | 6.20±0.09 | 8.25 | .537±.013 | .393±.007 | .554±.013 | .626±.014 | .488±.015 | .447±.013 | .455±.015 |
| g squadrons 3 | 600 | 43%±2% | 26.7±0.2 | 4.79 | 5.77 | 6.16±0.09 | 8.22 | .444±.013 | .412±.009 | .567±.013 | .613±.014 | .544±.015 | .432±.013 | .489±.015 |
| g squadrons 2 | 600 | 50%±2% | 27.4±0.2 | 4.79 | 5.75 | 6.26±0.09 | 8.07 | .547±.014 | .411±.007 | .486±.013 | .602±.015 | .456±.016 | .457±.013 | .540±.014 |
| g garr2 | 600 | 32%±2% | 25.3±0.2 | 4.77 | 6.04 | 6.51±0.10 | 4.70 | .615±.012 | .347±.009 | .581±.013 | .623±.014 | .439±.015 | .384±.013 | .511±.014 |
| g garr2 + squadrons 3 | 600 | 36%±2% | 25.8±0.2 | 4.60 | 5.94 | 6.31±0.09 | 4.50 | .524±.013 | .363±.009 | .625±.012 | .630±.014 | .481±.015 | .402±.013 | .474±.014 |
| m preset | 210 | 81%±3% | 29.9±0.2 | 4.14 | 5.02 | 5.56±0.10 | 6.09 | .548±.024 | .360±.011 | .633±.024 | .548±.024 | .527±.024 | .470±.021 | .414±.024 |
| m squadrons 3 | 210 | 84%±3% | 29.8±0.2 | 4.07 | 4.98 | 5.47±0.10 | 6.09 | .548±.024 | .333±.011 | .607±.025 | .579±.024 | .571±.023 | .488±.021 | .372±.024 |
| m squadrons 2 | 210 | 83%±3% | 30.3±0.1 | 4.01 | 4.95 | 5.70±0.11 | 5.93 | .519±.024 | .353±.012 | .676±.024 | .518±.024 | .548±.023 | .502±.020 | .383±.024 |
| m garr2 | 210 | 57%±3% | 28.1±0.3 | 4.22 | 5.57 | 6.16±0.14 | 3.24 | .573±.023 | .356±.011 | .598±.026 | .582±.024 | .490±.024 | .520±.021 | .382±.023 |
| m garr2 + squadrons 3 | 210 | 58%±3% | 28.2±0.3 | 4.18 | 5.54 | 6.21±0.13 | 3.27 | .554±.022 | .375±.012 | .591±.027 | .602±.025 | .525±.023 | .521±.020 | .333±.022 |

| run | landings/game | Britain tried / won | Channel British |
|---|---|---|---|
| g preset | 29.4 (51% won) | 79% / 57% | 24% |
| g squadrons 3 | 26.4 (47% won) | 65% / 46% | 44% |
| g squadrons 2 | 29.9 (40% won) | 72% / 49% | 21% |
| g garr2 | 35.1 (42% won) | 84% / 70% | 23% |
| g garr2 + squadrons 3 | 29.7 (37% won) | 68% / 56% | 48% |
| m preset | 14.8 (37% won) | 35% / 26% | 71% |
| m squadrons 3 | 14.3 (36% won) | 24% / 15% | 79% |
| m squadrons 2 | 16.2 (30% won) | 28% / 17% | 72% |
| m garr2 | 17.6 (30% won) | 35% / 27% | 73% |
| m garr2 + squadrons 3 | 17.5 (29% won) | 23% / 18% | 79% |

Squadrons (capacity 3) make the Channel a real fight: invaders must win at sea with the ships that carry the army, so British fleets hold the Channel about twice as often with greedy (24% → 44%, 23% → 48% with garrison battles) and Britain is invaded less (57% → 46% of greedy games, 26% → 15% mixed; with garrison battles 70% → 56% and 27% → 18%). Landings per game fall a little. Game length and other nations barely change; France loses most with greedy (no cheap transports for its many landings: .615 → .524 with garrison battles), and the scores spread less. Capacity 2 makes landings too weak to carry an army and loses the Channel effect (21%). Britain's own score does not improve (it was not losing through invasions so much as through its weak economy), and MCTS's naval play was tuned for transports. **Not adopted in this round**; recommended as the next naval rule to playtest (capacity 3), as it moves invasions of Britain toward "possible but rare" and is simpler for humans (one ship kind).

### The final preset

The diplomacy2 preset plus `battles.garrison`, with greedy's `garrison_odds` (default): the **g garr2** and **m garr2** rows above. TL 32%±2% / 57%±3% (was 44% / 81%), rounds 25.3 / 28.1, leader VP at round 30 6.51 / 6.16.

## Europe 1805: rules round 3 (2026-12-05, branch `rules3`)

Rules and agents: `docs/europe.md`, "Rules round 3". Runs: `runs/rules3/` (`run.sh`, `batch0.sh`..`batch4.sh`, `table.py`); statistics: `tools/rules3_stats.py LOGDIR` (place score per nation with its **standard error** over games, counters, overstays, access decisions, marshal fates). Fields as in `runs/diplomacy2`: **g** = 7 greedy, 600 games, seed 71; **m** = mixed (greedy, MCTS learned 100, wolf), 210 games, seed 72. Baseline = master (`arena-base`, map copy `europe-naval-base.json`). Standard errors: ~.013 per nation in g (.008 for Britain, whose scores vary less), ~.023 in m, so a difference between two g runs needs ~.035 to mean something (paired seeds help, but the games diverge quickly).

| run | TL | rounds | France | Britain | Austria | Prussia | Russia | Spain | Ottomans | counters (acc.) | access ends / stayed | killed / rookies |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| g-base | 44% | 26.7 | .537 ± .013 | .393 ± .007 | .554 ± .013 | .626 ± .014 | .488 ± .015 | .447 ± .013 | .455 ± .015 | 0.00 (0.00) | 0.000 / 0.000 | 6.34 / 0.00 |
| g-r3a (all rules, Stuart in S. England with 1) | 55% | 28.1 | .569 ± .013 | .386 ± .008 | .521 ± .014 | .622 ± .014 | .448 ± .016 | .437 ± .013 | .517 ± .015 | 0.50 (0.50) | 0.690 / 0.000 | 7.31 / 6.27 |
| g-r3b (+ final overstay agents) | 55% | 28.1 | .569 ± .013 | .387 ± .008 | .521 ± .014 | .622 ± .014 | .448 ± .016 | .437 ± .013 | .517 ± .015 | 0.50 (0.50) | 0.690 / 0.000 | 7.31 / 6.27 |
| g-norookie (r3b, dead stay dead) | 58% | 28.3 | .565 ± .013 | .382 ± .008 | .552 ± .013 | .624 ± .014 | .446 ± .016 | .422 ± .013 | .510 ± .015 | 0.50 (0.50) | 0.540 / 0.000 | 6.10 / 0.00 |
| g-lw1 (r3b, 1 win a level, after the turn) | 46% | 26.9 | .499 ± .013 | .410 ± .008 | .548 ± .013 | .623 ± .014 | .477 ± .015 | .452 ± .013 | .491 ± .015 | 0.43 (0.43) | 1.505 / 0.000 | 7.61 / 6.63 |
| g-oldlevels (r3b, 1 win, at once) | 50% | 27.1 | .505 ± .013 | .417 ± .008 | .529 ± .013 | .590 ± .014 | .474 ± .016 | .488 ± .013 | .497 ± .015 | 0.47 (0.47) | 1.337 / 0.000 | 7.72 / 6.62 |
| g-stuart2 (Stuart in Ireland with 2) | 56% | 28.2 | .524 ± .013 | .417 ± .008 | .565 ± .014 | .602 ± .014 | .495 ± .016 | .437 ± .013 | .460 ± .014 | 0.57 (0.57) | 0.707 / 0.000 | 7.41 / 6.52 |
| **g-stuart-se3 (preset: Stuart in S. England with 3)** | 56% | 28.1 | .562 ± .013 | .402 ± .008 | .530 ± .013 | .602 ± .014 | .487 ± .015 | .432 ± .013 | .486 ± .015 | 0.50 (0.50) | 0.670 / 0.000 | 7.25 / 6.35 |
| m-base | 81% | 29.9 | .548 ± .024 | .360 ± .011 | .633 ± .024 | .548 ± .024 | .527 ± .024 | .470 ± .021 | .414 ± .024 | 0.00 (0.00) | 0.000 / 0.000 | 6.60 / 0.00 |
| m-r3a | 90% | 30.5 | .579 ± .022 | .323 ± .012 | .611 ± .024 | .583 ± .024 | .480 ± .025 | .528 ± .019 | .395 ± .023 | 0.56 (0.56) | 0.443 / 0.000 | 7.34 / 6.52 |
| m-r3b | 91% | 30.5 | .578 ± .022 | .321 ± .012 | .610 ± .024 | .588 ± .025 | .478 ± .025 | .527 ± .019 | .398 ± .023 | 0.57 (0.57) | 0.452 / 0.000 | 7.33 / 6.51 |
| m-stuart2 (Stuart in Ireland with 2) | 90% | 30.6 | .545 ± .022 | .340 ± .013 | .610 ± .024 | .602 ± .023 | .529 ± .023 | .488 ± .021 | .385 ± .025 | 0.59 (0.59) | 0.562 / 0.000 | 7.87 / 7.03 |
| **m-stuart-se3 (preset)** | 90% | 30.6 | .566 ± .024 | .353 ± .013 | .590 ± .023 | .599 ± .025 | .497 ± .024 | .509 ± .020 | .386 ± .024 | 0.58 (0.58) | 0.529 / 0.000 | 7.69 / 6.82 |
| m-stuart2-lw1 (m-stuart2, 1 win a level, after the turn) | 80% | 29.7 | .517 ± .023 | .368 ± .012 | .627 ± .024 | .560 ± .025 | .551 ± .024 | .475 ± .021 | .401 ± .024 | 0.49 (0.49) | 0.867 / 0.000 | 8.66 / 7.50 |

Mixed-field agents (preset, m-stuart-se3): greedy .454 ± .014, MCTS .532 ± .014, wolf .538 ± .017 (base: .420 / .584 / .537; m-stuart2: .463 / .513 / .542; m-stuart2-lw1: .428 / .580 / .529). **MCTS loses .05–.07 with 2 wins a level and gets it back with 1**: the learned evaluation was fitted to logs where every win is a level, and MCTS idling more (90% at the limit) fits that. Retraining the evaluation on the new rules is the fix if the slower levels stay.

- **Counters:** ~0.55 a game (5% of offers), all accepted, asking ~2 points (1.8 g, 2.0 m). All accepted is by construction: an AI counters only with terms the proposer accepts by the same public rule. Offers outright accepted stay ~9.4–10 a game (AIs mostly offer what is accepted).
- **Overstays** stay rare (0.015 a game g, 0.03 m; 0.012 before): greedy armies don't linger in partners' land, and hosting them now costs the host. The host-break rule (a host breaks with a partner whose overstaying armies cost it more than breaking) never fired; treaties broken stay at ~0.07 a game (g).
- **Access ends:** 0.7 decisions a game (g), 0.56 (m); **no AI ever stayed regardless**. The guest armies are small when access ends (300 g games: 229 decisions, median 3 units, 15 empty, 3 of 10+) and the agents need p ≥ .85 and a province worth twice the breach. The mechanism is tested in `crates/engine/tests/rules3.rs`; it is a human's tool (or a future aggressive AI's).
- **Marshals:** killed ~7.4 a game (6.3 before: rookies are more armies to lose), rookies ~6.5 a game (almost every killed marshal comes back; the rest die within 2 turns of the game end). Victories ~97 a game, levels spent fall from ~63 to ~36 (2 wins a level), movement levels from ~24 to ~8 (greedy buys supply first when over the forage limit).
- **Game length:** greedy games reach the round limit in 56% instead of 44% (+1.5 rounds); mixed 90% instead of 81%. Isolation: the slower levels do it (g: r3b 55% vs lw1 46%, oldlevels 50%; m: 90% vs 80% with 1 win a level); rookies don't (norookie 58%). Leaving the round limit and `victory_vp` alone as asked; `victory_vp` 8 remains the lever (diplomacy2).
- **Britain:** the third marshal at Southern England with 1 unit of Wellington's garrison changed nothing (.386, mixed .323); in Ireland with an army of 2 (Ireland 3 units instead of 1, +2 units) Britain goes to .417 (g) and .340 (m), but a marshal in Ireland stops Irish revolts; in Southern England with 3 (9 units there instead of 7, the same +2) .402 (g) and .353 (m), the same within the error. Adopted: Southern England with 3. Mixed Britain stays the lowest (.34; .36 before): its marshals win ~2 battles a game, so the slower levels and rookies hardly touch it. France and the Ottomans move most between runs (±.04), within ~2–3 SE of the baseline.
- With the preset every nation stays within .35–.61 in both fields (g: .40–.60; m: .35–.60); no recalibration beyond Stuart's 2 units (target .35–.65; Britain mixed .353, .360 before).

## Europe 1805: preset round 4 (2026-12-05, branch `preset4`)

The user's decisions: infantry attack 2, the marshal die and no Ottoman reform penalty in the preset; then the full preset measured, difficulty labels, and long games. Rules: `docs/europe.md`, "Preset round 4". Runs: `runs/preset4/run.sh FIELD NAME RULES`. Fields as in `runs/battles`: **g** = 7 greedy, 600 games, seed 71; **m** = greedy / wolf / `mcts:eval=learned,iterations=100`, 210 games, seed 72; **G** / **M** = the same fields for long games (100 games; 9 deals × 7 seats = 63 games). Batches: `batch0.sh` (baseline: main 1dd471d, binary `arena-main` and map copy `europe-naval-main.json`), `batch1.sh` (the new preset `arena-p4` and isolations on the old map), `batch2.sh` (long games). Tables: `tools/preset4_stats.py RUN... [--md] [--long]` (place score, outright win rate and first-place share per nation, with standard errors over games; `--long` adds the round of the winner) and `tools/battle_stats.py`. Columns as in "battle rules": TL = share at the 30-round limit; rounds = mean `result.rounds` (one past the last round played); VP@n = the leader's VP at the end of round n (games still running); nation columns = mean place score ± SE.

### The preset and isolations

| run | games | TL | rounds | VP@10 | VP@20 | VP@30 | conq/round | Fra | Bri | Aus | Pru | Rus | Spa | Ott |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| g main (baseline) | 600 | 60%±2% | 28.4±0.2 | 4.46 | 5.51 | 5.87±0.07 | 4.64 | .655±.012 | .333±.008 | .639±.012 | .621±.014 | .430±.014 | .358±.013 | .464±.014 |
| g inf 2 only (Ottoman reform kept) | 600 | 37%±2% | 25.9±0.2 | 4.72 | 5.71 | 6.23±0.09 | | .605±.012 | .377±.008 | .530±.013 | .608±.013 | .577±.015 | .484±.013 | .320±.015 |
| g marshal die only (Ottoman reform kept) | 600 | 52%±2% | 27.1±0.2 | 4.89 | 5.77 | 6.06±0.07 | | .655±.011 | .346±.008 | .614±.013 | .676±.013 | .531±.014 | .361±.012 | .316±.014 |
| g inf 2 + die, Ottoman reform kept | 600 | 39%±2% | 25.6±0.2 | 4.93 | 5.83 | 6.31±0.09 | | .572±.012 | .371±.008 | .540±.013 | .686±.013 | .533±.015 | .461±.012 | .337±.015 |
| **g preset round 4** | 600 | 45%±2% | 26.7±0.2 | 4.76 | 5.72 | 6.11±0.08 | 7.60 | .569±.012 | .368±.008 | .532±.014 | .621±.014 | .498±.015 | .449±.013 | .463±.015 |
| g preset, support 3 | 600 | 47%±2% | 26.7±0.2 | 4.86 | 5.75 | 6.05±0.09 | | .431±.013 | .417±.011 | .537±.013 | .646±.013 | .545±.015 | .404±.013 | .520±.014 |
| m main (baseline) | 210 | 83%±3% | 30.1±0.2 | 3.92 | 4.79 | 5.47±0.10 | 3.15 | .629±.023 | .319±.012 | .596±.024 | .602±.024 | .502±.024 | .492±.019 | .360±.023 |
| m inf 2 + die, Ottoman reform kept | 210 | 61%±3% | 28.2±0.3 | 4.49 | 5.47 | 5.68±0.12 | | .445±.024 | .392±.011 | .579±.025 | .589±.023 | .537±.025 | .499±.022 | .459±.024 |
| **m preset round 4** | 210 | 57%±3% | 27.8±0.3 | 4.50 | 5.49 | 6.18±0.13 | 5.98 | .422±.022 | .425±.011 | .570±.025 | .567±.023 | .500±.027 | .511±.023 | .505±.024 |

Outright win rate (sudden death or conquest) / first place (any game end):

| run | Fra | Bri | Aus | Pru | Rus | Spa | Ott |
|---|---|---|---|---|---|---|---|
| g main | 8%±1% / 20%±2% | 0% / 0% | 8%±1% / 22%±2% | 16%±1% / 28%±2% | 5%±1% / 13%±1% | 0% / 2%±1% | 4%±1% / 14%±1% |
| **g preset round 4** | 5%±1% / 11%±1% | 0% / 0% | 6%±1% / 16%±1% | 22%±2% / 30%±2% | 12%±1% / 21%±2% | 0% / 3%±1% | 10%±1% / 20%±2% |
| m main | 5%±1% / 25%±3% | 0% / 0% | 3%±1% / 24%±3% | 6%±2% / 27%±3% | 2%±1% / 12%±2% | 0% / 3%±1% | 1%±1% / 9%±2% |
| **m preset round 4** | 2%±1% / 7%±2% | 0% / 0% | 8%±2% / 25%±3% | 13%±2% / 23%±3% | 10%±2% / 22%±3% | 0% / 4%±1% | 10%±2% / 18%±3% |

Eliminated by the end (preset round 4): g France 10%, Britain 18%, Austria 20%, Prussia 16%, Russia 29%, Spain 30%, Ottomans 32%; m France 26%, Britain 0%, Austria 21%, Prussia 11%, Russia 29%, Spain 25%, Ottomans 27%.

| run | army: n/game, att win, loss ratio, rounds | garrison: n/game, att win, ratio, rounds | att / def retreats | landings/game | Britain tried / won | Channel British |
|---|---|---|---|---|---|---|
| g main | 84.9, 79%, 0.73, 1.8 | 54.0, 89%, 0.80, 2.2 | 20.0 / 10.2 | 37.2 (41% won) | 81% / 64% | 23% |
| g preset round 4 | 69.1, 80%, 0.66, 1.6 | 142.9, 91%, 0.65, 1.8 | 15.4 / 6.8 | 32.7 (55% won) | 87% / 70% | 23% |
| m main | 73.9, 64%, 1.11, 1.9 | 85.3, 48%, 1.68, 2.0 | 54.1 / 10.5 | 18.2 (33% won) | 33% / 24% | 73% |
| m preset round 4 | 68.0, 71%, 0.83, 1.5 | 162.8, 67%, 0.97, 1.7 | 41.5 / 8.0 | 15.6 (48% won) | 32% / 18% | 70% |

Mixed field, place score by agent: main greedy .505±.014 / wolf .433±.016 / MCTS .560±.015; preset round 4 greedy .464±.013 / wolf .451±.017 / MCTS .603±.015.

Findings:
- **The baseline was long.** The two merged rounds together (garrison battles shortened games, rules round 3's slower levels lengthened them) reach the round limit in 60% (g) / 83% (m) of games, more than either alone (32% / 57% and 56% / 90%). France (.655) and Austria (.639) led, and Spain (.358), Britain (.333) and, in the mixed field, the Ottomans (.360) trailed.
- **Infantry attack 2 and the marshal die** shorten games again: TL 60% → 45% (g), 83% → 57% (m). The leader's VP at round 30 rises 5.87 → 6.11 and 5.47 → 6.18, and conquests per round go from 4.6 to 7.6 (g). Garrison attacks are cheaper to win, so there are almost three times as many (54 → 143 a game, 91% won), and defending armies retreat less (10.2 → 6.8). Infantry 2 does most of the shortening (37% alone vs 52% for the die alone).
- **The Ottomans:** as in the battle round, each rule alone drops them to .32 (g), and both together with the reform penalty to .337. Removing the penalty brings them to .463 (g) / .505 (m) and Prussia from .686 back to .621. **The Janissary decay stays**: with it the Ottomans are mid-table and win outright 10% of the time in both fields.
- **Support:** `supported_attack` 3 (an artillery bonus on top of attack 2) made France fall from .569 to .431 and Britain rise to .417, with no change in length. The cause wasn't investigated: greedy France may buy artillery the bonus favours less than its enemies' (its unit mix wasn't measured). Kept at 2: no bonus.
- **Balance:** every nation is within .37–.62 (g) and .42–.57 (m), the most even mixed field so far. Britain .368 / .425 (was .333 / .319). France in the mixed field fell from .629 to .422. A guess, not measured: cheaper attacks help MCTS most (.560 → .603), and France has the most neighbours to attack it.
- **MCTS** is not broken by the new battle values (it gains .04). The learned evaluation still predates rules round 3 (refit deferred).
- **Greedy speed** is unchanged: single-thread 40 games × 7 seats, seed 5: main 40 ms, preset round 4 32 ms per seat-game.

### Long games (round limit 100)

The final preset with `max_rounds` 100, sudden death at 9 VP (the preset) or 8 VP (`scenario_rules.victory_vp`): 100 greedy games (G, seed 71), 63 mixed games (M, seed 72). "Round of the winner" = the round at whose end a nation held the VP (`result.rounds` − 1). Quartiles over all games; every game had a winner by round 100.

| run | winner by round: Q1 / median / Q3 | no winner by 30 | by 45 | by 60 | by 100 | rounds (mean) |
|---|---|---|---|---|---|---|
| G 9 VP | 22 / 29 / 39 | 41%±5% | 14%±3% | 1%±1% | 0% | 32.2±1.2 |
| G 8 VP | 17 / 24 / 32 | 26%±4% | 8%±3% | 2%±1% | 0% | 27.0±1.1 |
| M 9 VP | 25 / 36 / 45 | 60%±6% | 24%±5% | 10%±4% | 0% | 38.6±2.0 |
| M 8 VP | 20 / 27 / 38 | 38%±6% | 14%±4% | 3%±2% | 0% | 31.3±1.7 |

Winners (games): G 9 VP Prussia 32, Russia 20, Austria 19, Ottomans 16, France 10, Spain 3; G 8 VP Prussia 35, Russia 25, Austria 14, Ottomans 12, France 10, Spain 4; M 9 VP Austria 21, Russia 15, Ottomans 13, Prussia 9, Spain 3, France 2 (by agent: MCTS 31, greedy 19, wolf 13); M 8 VP Austria 19, Prussia 14, Russia 13, Ottomans 10, Spain 4, France 3 (MCTS 28, greedy 22, wolf 13). **Britain never won**, even with 100 rounds.

Leader's VP at the end of round n (mean over games still running, count in brackets):

| run | 10 | 20 | 30 | 40 | 45 | 50 | 60 |
|---|---|---|---|---|---|---|---|
| G 9 VP | 4.70 (100) | 5.80 (88) | 6.19 (47) | 6.50 (22) | 6.33 (15) | 7.00 (11) | 6.0 (1) |
| G 8 VP | 4.70 (100) | 5.53 (68) | 5.68 (28) | 5.42 (12) | 6.00 (9) | 6.00 (3) | 6.5 (2) |
| M 9 VP | 4.35 (63) | 5.23 (56) | 5.85 (39) | 6.13 (23) | 6.39 (18) | 6.07 (14) | 7.1 (8) |
| M 8 VP | 4.40 (63) | 5.14 (50) | 5.63 (27) | 5.64 (14) | 5.11 (9) | 6.62 (8) | 5.5 (2) |

- For the planned 40–45 rounds with seasons: at 9 VP, 86% (greedy) / 76% (mixed) of games would end by sudden death by round 45, and at 8 VP 92% / 86%. The games still running at 45 have a leader at ~6.3 VP, 2–3 cities short, and they creep up slowly (about +0.3 VP every 10 rounds): long stalemates, not near misses.
- The long-game place scores (G 9 VP: France .593, Britain .398, Austria .515, Prussia .633, Russia .510, Spain .437, Ottomans .413; M 9 VP: .392 / .508 / .590 / .532 / .476 / .481 / .521; SE ~.03–.05) show the same pattern as the 30-round fields within their larger errors. Britain does better in long mixed games (.508) because others are eliminated around it.
- Seasons will change pace (winter turns), so these are upper bounds on decisiveness per round, not a forecast.

### Difficulty labels

From the g and m preset rows (criteria and blurbs in `docs/europe.md`, "Difficulty labels"): Prussia Easy (.594 mean place, 22% / 13% outright wins), Austria Easy (.551, just over the line), Russia Normal (.499), France Normal (.496: .569 g but .422 m), Ottomans Normal (.484), Spain Hard (.480, but no outright wins in either field), Britain Very hard (.397, never wins). France and Britain were expected to be easy and are not, by this measure. Britain is the safest nation (never eliminated in the mixed field), but it can't win.
