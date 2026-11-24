# Task: MCTS with greedy rollouts and greedy priors

## Background

Repo: `/home/alex/projects/strategy-game`. Read first:
- `README.md`: build and run commands. Rust lives in `~/.cargo/bin`, so run `export PATH=$HOME/.cargo/bin:$PATH`.
- `docs/notes.md` (formerly in `plan.md`), sections "MCTS baseline" and "Phase 1".
- `crates/ai/src/mcts.rs`: the current agent.
- `crates/ai/src/greedy.rs`: the heuristic agent to reuse.
- `crates/ai/src/baseline.rs`: `AggressiveAgent`, the current rollout policy.

Current state (480-game tournament on 3 maps, score from 1 for first place to 0 for last):
`greedy` 0.757 > `mcts:iterations=2000` 0.472 ≈ `mcts` 0.464 > `aggressive` 0.377.

Four times the iterations gave no measurable gain. The working hypothesis is that MCTS's value estimates are *biased*, not just noisy. The rollouts play `aggressive` for every player, and the evaluation (shares of territory, armies and income) knows nothing about region bonuses or threats. The tree only reaches about 0.5 player-turns ahead, so nearly all of the value signal comes from rollouts and evaluation.

**The question this task answers:** does search add value on top of a decent heuristic? In other words, can MCTS with greedy rollouts and/or greedy priors beat plain `greedy`, and does it now improve with more iterations?

## Steps

### 1. Make greedy cheap to call as a policy

- `GreedyAgent::new` builds `BattleOdds::new(80)` per instance. Share one table instead: use the static `sampler()` in `mcts.rs`, a shared `Arc<BattleOdds>`, or a `OnceLock` like `mcts::sampler()`. Constructing a greedy policy for rollouts must be free.
- `Scored.note` builds a `String` for every candidate on every call, which is wasteful in rollouts. Only build notes when tracing, e.g. an `explain: bool` argument or a separate scoring path that returns only `(Action, f64)`.
- Expose a policy API that doesn't need `Observation` or `ActContext` plumbing, e.g.
  `pub fn choose(&self, s: &GameState, legal: &[Action]) -> Action`, and
  `pub fn score_actions(&self, s: &GameState, legal: &[Action], out: &mut Vec<(Action, f64)>)`, which feeds the priors in step 3.
  - `score_actions` must return a score for every action passed in, including ones greedy normally ignores (single-roll `Attack`, partial placements). Give those a low default score.
- Keep `GreedyAgent`'s behaviour **identical**. Add a test that, for a fixed seed, a greedy-vs-greedy game log is byte-identical before and after the refactor: write the log before changing anything and compare.

### 2. Configurable rollout policy

Add to `MctsConfig` (keeping `#[serde(default, deny_unknown_fields)]`):
- `rollout_policy`: `"aggressive" | "greedy" | "random"`. Keep the default `"aggressive"` for now, so existing results reproduce.
- `rollout_epsilon: f64` (default 0.0): with this probability, play a uniformly random action from the coarse action set instead. Some randomness usually helps rollouts.
- The rollout uses `greedy` with its default `GreedyConfig`. Optionally add `rollout_greedy: GreedyConfig`. That's not required.

### 3. Greedy priors (PUCT selection)

Add:
- `selection`: `"uct" | "puct"`, default `"uct"`.
- `prior_temperature: f64` (default 1.0) and `c_puct: f64` (default ~1.5, tuned later).

How it should work:
- On a node's first visit, score its coarse actions with `greedy.score_actions` and turn the scores into priors with a softmax: `P(a) ∝ exp(score/temperature)`. Store the prior on the child node, or in a per-node prior list.
- **Selection with PUCT:** `Q(a) + c_puct * P(a) * sqrt(N_avail) / (1 + n(a))`.
  - `N_avail` is the availability count, already tracked for open-loop MCTS.
  - Q for unvisited children: use the parent's mean value, or 0.5.
  - Under PUCT, children no longer all have to be expanded before selection.
- **Under UCT,** expand untried actions in descending prior order instead of at random. That's a cheap win even without PUCT.
- Watch out for open-loop subtleties: the legal set at a node varies with the sampled dice. Compute priors from the *current* sample's state the first time each action is seen, and keep them.

### 4. Speed check

- Add rollout policies to the `bench` subcommand, or write a small criterion bench in `crates/ai`. Report the cost of one iteration (µs) for aggressive, greedy and random rollouts, at `rollout_turns` 4.
- Profile with `cargo build --release` (release builds already include symbols) plus `perf` if it's available. If greedy rollouts are much slower, record where the time goes; `legal_actions`, `threat()` and `region_share()` are likely suspects.

### 5. Experiments

Use the duplicate tournament: `./target/release/arena tournament ...`.
- **Maps:** `maps/twin-seas.json`, `maps/gen-1-42.json`, `maps/gen-2-42.json`, `maps/japan-provinces.json`.
- **Format:** 4 players, at least 40 deals. Run long tournaments in the background and limit threads if needed.
- Always include `greedy` and the old baseline `mcts` as reference points.

| Run | Agents (besides `greedy`, `mcts`) | Question |
|---|---|---|
| A | `mcts:rollout_policy=greedy`, `mcts:rollout_policy=greedy,rollout_epsilon=0.1` | Do greedy rollouts fix the bias? |
| B | `mcts:selection=puct`, `mcts:selection=puct,rollout_policy=greedy` | Do priors help, alone and combined? |
| C | best of A/B at `iterations=` 200, 500, 2000 | Does it now *scale* with budget? |
| D | best of A/B at `rollout_turns=` 0, 2, 4, 8 | How much of the value comes from rollouts vs evaluation? |

- For each run, report the summary table (score ± standard error, wins, ms per game). A difference counts as real only if it exceeds about 2 combined standard errors.
- Also report the search-depth stats from a few logged games, using `play` with tracing and summarising `decision.stats`. The stats fields are listed in `mcts.rs`'s `SearchStats`; there's an example summariser in the task notes below.

### 6. Tests and hygiene

- Every new config option gets parsed and exercised in the arena test `every_agent_plays_legally_on_many_maps`. Add a few `mcts:...` variant specs with small iteration counts to keep it fast.
- Same seed and same config must still give a byte-identical log; add an `mcts` case to `logs_are_byte_identical_for_same_seed`.
- `cargo test --release --workspace` and `cargo clippy --release --workspace --all-targets` must both be clean, with no new warnings.

## Deliverables

- The code changes in `crates/ai`, plus `crates/arena` if needed for bench.
- Append a section "MCTS with greedy rollouts / priors" to `plan.md`: the result tables for runs A–D, iteration cost, depth stats, and a short conclusion. Did search beat greedy? Does it scale? What's the next bottleneck?
- Don't commit. Leave the changes in the working tree and report back with a summary.

## Notes

- Don't change engine rules or the log format.
- Keep defaults backwards compatible, so `mcts` with no params behaves exactly as now.
- Possible stretch, only if A–D are done and clear: use `greedy`-style features in `evaluate()` (region progress, border pressure) as an option `eval: "shares" | "greedy"`.
- Depth summariser: parse `runs/.../*.jsonl` lines of `"type":"action"` with `decision.stats.iterations` present, and average `mean_tree_depth`, `max_tree_turns`, `mean_tree_turns` and `mean_horizon_turns`.
