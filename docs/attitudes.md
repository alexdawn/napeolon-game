# Attitudes, personalities and difficulty

Branch `attitudes`. This implements and extends the "Opponent dynamics and diplomacy" section of `plan.md`. The goal is fun, not raw strength. AIs remember who hurt and who helped them, check a runaway leader, and treat human players according to a difficulty level, without playing worse against each other.

Code: `crates/ai/src/attitudes.rs` (model, tracker, personalities, difficulty), hooks in `greedy.rs`, `wolf.rs`, `hahn.rs` and `mcts.rs`, the tracker in `arena::play_match`, `crates/play/src/attitudes.rs` (difficulty and personalities in human play), and `viewer/js/attitudes.js` (the attitude panel). Stats: `tools/fun_stats.py`.

## Model

Each AI seat i keeps an attitude βᵢⱼ toward every other player j, and plays for

  uᵢ = pᵢ + Σⱼ β'ᵢⱼ · pⱼ

where p is P(win) from the learned evaluation (`features::LearnedEval`, the built-in weights) and β' is β after the near-win fade and the leader term:

  β'ᵢⱼ = (β > 0 and 3+ players alive ? β · max(0, 1 − pⱼ/p_fade) : min(β, 0)) − leader · Lⱼ

with Lⱼ = max(0, pⱼ − 1/k) / (1 − 1/k), j's P(win) above a fair share among the k living players, scaled to [0, 1].

- β > 0 is friendly: i is happy to see j do well, and prefers other targets.
- β = 0 is plain self-interest.
- β < 0 is hostile: i gains from hurting j (retaliation).
- **Only one player can win.** Friendship fades as j nears winning (gone at pⱼ = p_fade), and ends when j is the last opponent. Without that last rule, a friendly AI and a small human on Easy stalled for 100+ rounds (see the calibration notes).
- **Leader pressure** lowers β' toward whoever is ahead, so the heuristic agents gang up on a runaway leader. MCTS already does this by maximising its own P(win); the term adds to it.

### Measuring harm and help

Nothing is hand-tabled. The tracker (`Diplomacy`, once per game, since attitudes are public) scores each of j's combat actions by the change in every other player's P(win) across it. A combat action is an attack or blitz together with its occupy, or an army battle until it ends. It counts when j's action reduced someone else's armies or took a territory.

- If the action touched i (i lost armies or a territory) and i's P(win) fell, that's **harm**.
- If it didn't touch i (j hit someone else) and i's P(win) rose, that's **help**: for example, j attacking i's main rival or the leader.
- One evaluation per combat action (cached between consecutive ones) and one per turn start. A heuristic-field tournament with attitudes takes about 1.7x as long (800 games: 3.5 s → 5.7 s on 14 threads); with MCTS the cost is lost in the search.

Measured magnitudes in P(win) (a twin-seas game, 4 players): taking a lone territory, median 0.024; breaking a region bonus, median 0.087 (up to 0.15); help, median 0.019. The unit test `harm_ordering_card_grab_vs_bonus_break` pins the order: a bonus break costs more than twice a 1-army card grab.

### Update

At the start of each of i's turns, for every other living player j:

  β ← rest + λ · (β − rest) − κ_harm · harm + κ_help · help, clamped to [β_min, β_max]

then harm and help are reset. λ is the decay (forgiveness). κ_harm > κ_help by default (slow to trust). The resting value can depend on strength: `rest + fear · max(0, pⱼ − pᵢ) − prey · max(0, pᵢ − pⱼ)`.

**Passing through:** when i takes back a territory that j took from it since j's last turn, half that conquest's harm is forgiven at once (`RETAKE_REFUND`).

### How agents use it

Attitudes reach agents through `ActContext::attitudes` (an `AttitudeView`), and only seats that play by attitudes get it. With no attitude seat in a game there is no tracker, and play is exactly as before. The golden-log tests (`greedy_log_matches_golden`, `attitudes_off_logs_match_golden`, covering greedy, wolf, hahn, random, passive, aggressive and MCTS with both evaluations) pin that.

- **MCTS:** backs up uᵢ instead of pᵢ at every node, for the player who moved into it. Each player's utility uses that player's own attitudes, since they are public: "Wolf hates Hahn, so Wolf won't attack me" is in the tree. The greedy priors and the greedy rollouts also weigh targets by each mover's attitudes. Toward a human seat, a difficulty can add a **root mercy term** (`mcts_mercy`, below).
- **greedy:** a conquest's target value is multiplied by `attack_mult = clamp(1 − sensitivity · β', 0.1, 3)`. With the default sensitivity of 2.5, β' = 0.3 gives ×0.25 and β' = −0.3 gives ×1.75.
- **wolf:** a blitz gains `(attack_mult − 1) · P(win) · 0.1`, about the evaluation value of one conquest.
- **hahn:** keeps its random choice among High Chance attacks, but drops targets with `attack_mult < 0.4` and weights the rest by `attack_mult²`.

## Spec keys

On any agent spec (the arena, the play server):

| key | meaning |
|---|---|
| `personality=NAME` | play by attitudes with a preset (below) |
| `attitudes=true` | the same as `personality=neutral`; `attitudes=false` turns attitudes off even with other keys |
| `att_rest`, `att_decay`, `att_kharm`, `att_khelp`, `att_min`, `att_max`, `att_fade`, `att_leader`, `att_fear`, `att_prey`, `att_sens` | override one parameter (implies `neutral` if no personality is named) |
| `human=easy\|normal\|hard\|expert` | the seat counts as a human for attitude purposes (calibration stand-in): AIs use the difficulty's range toward it, and it has no attitudes of its own |
| `h_rest`, `h_min`, `h_max`, `h_fade`, `h_leader`, `h_help`, `h_harm`, `h_mcts` | override the human range (with `human=`; `h_mcts` is the MCTS mercy). Any override makes Hard use the given range instead of each AI's personality |

Example: `arena tournament ... --agent greedy:personality=vengeful --agent mcts:selection=puct,rollout_policy=greedy,eval=learned,personality=neutral,att_leader=1`.

## Personalities

All presets start from `neutral` and change what's listed.

| personality | rest | λ (decay) | κ_harm | κ_help | range | p_fade | leader | other | in short |
|---|---|---|---|---|---|---|---|---|---|
| neutral | 0 | 0.85 | 4 | 2 | [−0.3, 0.3] | 0.6 | 0.5 | sensitivity 2.5 | remembers harm and help, forgives in time |
| trusting | 0.1 | 0.7 | 3 | 5 | [−0.3, 0.4] | | | | warms quickly, forgives quickly |
| vengeful | | 0.95 | 8 | 1.5 | [−0.5, 0.3] | | | | hits back hard and long |
| grudger | | 0.99 | 5 | 0 | [−0.4, 0.3] | | | | never forgives, never warms |
| fearful | | | 2 | | [−0.3, 0.5] | | 0 | fear 1.5 | appeases whoever is stronger (farmable on purpose) |
| opportunist | | 0.6 | 2 | 1 | | | 0.3 | prey 1.5 | short memory, preys on the weak |
| balancer | | | | | | | 1.5 | | gangs up on the leader |

## Difficulty (human seats)

Four levels. Difficulty changes how the AIs treat humans, not how well they play, so AIs playing each other look the same at every level.

- **Hard is unbiased:** each AI treats a human exactly as it treats another AI, with its own personality's rest, range, p_fade, leader pressure and κ (for neutral: rest 0, [−0.3, 0.3]). Hard AIs can be as friendly to a human as they are to each other.
- **Easy, Normal and Expert are biased:** β toward a human seat uses the level's resting value and range. Trust toward humans grows at half speed (κ_help × 0.5) and grudges at 1.5x (κ_harm × 1.5), so "be nice, then stab" can't farm the AIs; a fearful personality still can, deliberately.

| level | rest | range | p_fade | leader pressure toward the human | MCTS mercy |
|---|---|---|---|---|---|
| Easy | 0.3 | [0.15, 0.6] | 0.9 | × 0.5 | 0.55 |
| Normal | 0 | [−0.3, 0.3] | 0.6 | × 0.6 | 0.9 |
| Hard (unbiased) | personality | personality ([−0.3, 0.3] for neutral) | personality | × 1 | 0 |
| Expert | −0.15 | [−0.4, −0.05] | 0.6 | × 1.5 | 0 |

Expert is the old Hard. Easy and Normal were recalibrated for fixed cards (see Results), and Easy's mercy raised 0.5 → 0.55 after greedy's retune (2026-11-28); the earlier table, calibrated over both card rules, was Easy 0.5 [0.3, 0.8] with no leader pressure and Normal 0.1 [−0.15, 0.35].

**MCTS mercy.** The utility term alone can't make MCTS spare a human. Most Easy games against MCTS end in a duel between the human and MCTS, and with two players left `pᵢ + w·pⱼ = pᵢ(1 − w) + w` ranks moves exactly as pᵢ does for any w < 1 (and "friendship ends with two players left" sets w = 0 anyway). Scaling β toward humans for MCTS seats (×4, ×10) moved the stand-in from .10 to .13 at Easy. So a biased level adds a root term instead: an MCTS seat's root actions that attack the human (attack, blitz, landing, march) are credited

  mercy · max(0, 1 − p_h/0.9) · (1 − pᵢ) · max(0, 1 + β − leader·L_h)

less, from the turn-start P(win). It is the MCTS counterpart of the heuristics' attack multiplier: a reluctance to attack the human that grows with β, shrinks with grudges and with the human's lead, and holds in the final duel. It fades as either side nears winning, so a dominant AI still finishes the game: without the (1 − pᵢ) factor, mercy 0.1 sent 64% of Easy games to the turn limit. The search is otherwise unchanged (tree, priors, rollouts), so MCTS plays the other AIs exactly as before. Hard has no mercy (it would bias), and Expert none (MCTS already crushes the stand-in there). Biasing the priors was not tried: PUCT priors only steer where the search looks, and the greedy priors already carry the attitude multiplier.

In the play server, the new-game screen has a Difficulty select (Easy, Normal by default, Hard, Expert, Off) and a personality select per AI seat (random by default; the pick is fixed by the game seed). Only `greedy`, `wolf`, `hahn` and `mcts` play by attitudes; other kinds are left as they are. The play page shows each AI's attitude toward the human as a label with its latest reason: "greedy (vengeful): wary: you broke its Westmarch bonus". It adds "sees you as the leader" when the human's P(win) is well above a fair share. Labels: friendly ≥ 0.4, warm ≥ 0.15, neutral > −0.1, wary > −0.25, otherwise hostile. The replay viewer shows the same panel for every pair.

## Logs

A game with any attitude seat adds an `attitudes` block (β matrix, P(win), incidents) to every `turn_end` line, and an `attitude` object to those seats' header config. See docs/log-format.md. Older logs read as before.

## Results (2026-11-27)

Method as in docs/notes.md: duplicate-format tournaments on 4 maps (twin-seas, gen-1-42, gen-2-42, japan-provinces), 4 players, both card rules, with the same seeds for attitudes off and on, so the comparisons are paired. P = `mcts:selection=puct,rollout_policy=greedy,eval=learned`. "On" means every seat `personality=neutral`. Fun metrics come from `tools/fun_stats.py` (mean ± se over games):

- `lead`: changes of the territory leader between rounds;
- `comeback`: decisive games won by a player outside the top 2 at the halfway round;
- `snow`: decisive games won by the round-5 leader;
- `close`: 1 − (top − second territory share) at three quarters of the game;
- `feuds` / `allies`: pairs per game whose mutual β stayed below −0.15 / above 0.15 for 3+ rounds.

Runs and logs are in `runs/att/` (the logs are gzipped). The mixed and MCTS fields (E1, E3) ran before the "friendship ends with two players left" rule and the final difficulty table. Neither matters without humans, except in rare two-player endgames between friendly AIs.

### Fun: attitudes off vs on

| field | cards | games | rounds | turn limit | lead changes | comeback | snowball | close | feuds | allies |
|---|---|---|---|---|---|---|---|---|---|---|
| greedy ×2, wolf, hahn (F2) | esc | 800 | 35.0 → 36.5 | .084 → .086 | 4.78 → **6.32** | .312 → **.399** | .375 → **.283** | .652 → .690 | 1.96 | 0.09 |
| | fixed | 800 | 22.2 → 35.3 | .006 → .007 | 3.93 → **8.04** | .245 → **.364** | .424 → **.287** | .731 → .813 | 2.94 | 0.22 |
| P, greedy, wolf, hahn (E1) | esc | 192 | 24.2 → 23.5 | .042 → .036 | 3.80 → **4.97** | .223 → **.351** | .527 → **.395** | .705 → .747 | 1.75 | 0.04 |
| | fixed | 192 | 17.8 → 19.4 | .010 → .000 | 2.92 → **4.52** | .189 → **.297** | .492 → .401 | .667 → .775 | 2.23 | 0.07 |
| 4 × P (E3) | esc | 192 | 103 → 97 | .453 → .401 | 6.41 → **8.63** | .314 → .400 | .295 → .243 | .531 → .576 | 2.67 | 0.15 |

Standard errors: lead ±0.1–0.35, rates ±0.017 (F2), ±0.035 (E1), ±0.045 (E3).

- Every field gets more lead changes (+30% to +100%), more comebacks (+9 to +13 points) and fewer snowballs (−5 to −14 points).
- **Greedy's snowball is checked.** In the heuristic field, greedy converted a round-5 lead 30% → 23% of the time (escalating cards) and 36% → 32% (fixed). Wolf, the strongest heuristic, went 60% → 48% and 76% → 36%.
- MCTS still dominates mixed fields (E1: 0.917 → 0.885 score; 157 → 151 wins of 192). Attitudes change how it wins, not whether.
- **Feuds form** (about 2–3 mutual feuds per game). **Alliances are rare** (0.04–0.2 per game), because harm is far larger and more frequent than help (κ_harm > κ_help).
- **Alliances don't stall games:** the turn-limit rate is unchanged or lower. But games get longer under fixed cards in the heuristic field (22 → 35 rounds), because the leader keeps being pulled back. The tuning table shows that the leader term causes it.

### Tuning (one parameter at a time around neutral; heuristic field, 400 games per cell per card rule)

| change | effect (vs neutral; esc / fixed) |
|---|---|
| `att_leader=0` | the fun gain mostly disappears: lead changes 6.3 → 5.1 / 7.7 → 4.2, snowball .27 → .35 / .29 → .39, length back to 30 / 22 rounds |
| `att_leader=1` | lead changes 6.7 / 9.8, fixed-card games 39 rounds |
| `att_decay=0.7` / `0.95` | feuds 0.95 / 2.6 per game (esc); comebacks .35 / .43 |
| `att_kharm=2` / `8` | feuds 1.1 / 2.5; alliances 0.2 / 0.04 |
| `att_khelp=1` / `4` | alliances 0.00 / 0.69 (esc), 0.01 / 1.42 (fixed), with no rise in turn limits |
| `att_fade=0.4` / `0.8`, `att_sens=1.5` / `4` | within noise |

**Conclusion:** leader pressure produces the comebacks and the checked snowballs. Reciprocity (κ, λ) produces the feuds and alliances, and so the character, and adds little to the aggregate fun numbers. The neutral defaults sit in the middle and are kept. `att_khelp=4` is the knob for visible alliances. `att_leader` trades game length against comebacks.

### Strength (2 vs 2, attitudes on vs off)

| agents | cards | games | on score (adjudicated) | draw | decisive |
|---|---|---|---|---|---|
| greedy | esc / fixed | 320 / 320 | .540 / .527 (±.015) | .493 / .524 | .515 / .526 |
| wolf | esc / fixed | 320 / 320 | .516 / .509 (±.015) | .516 / .509 | .516 / .509 |
| P | esc | 96 | .524 ± .028 | .480 | .456 (n = 120 seat-games) |
| P | fixed | 96 | .493 ± .028 | .493 | .493 (no turn limits) |

Attitudes don't cost the heuristic agents strength; greedy gains slightly from leader pressure. For MCTS it is about even within the noise (37% of the escalating games hit the turn limit). Attitude-on MCTS ranks better on adjudication and slightly worse in decisive games.

### Personalities (all seven against each other; random lineups, 640 games per card rule)

| personality | greedy esc | greedy fixed | wolf esc | wolf fixed |
|---|---|---|---|---|
| neutral | .489 | .466 | .502 | .525 |
| trusting | .424 | .488 | .505 | .517 |
| vengeful | .551 | .499 | .498 | .488 |
| grudger | .550 | .443 | .477 | .485 |
| fearful | .462 | **.583** | **.544** | .524 |
| opportunist | .483 | .548 | .491 | .502 |
| balancer | .533 | .476 | .486 | .463 |

Score ± 0.02. No personality dominates: they spread over ±0.06 with no consistent order across card rules, so the choice can be made for flavour. (Greedy-only fields with escalating cards hit the turn limit in 56% of games; see the big-stack issue below.)

### First calibration (both card rules; its Hard is today's Expert; greedy stand-in marked as human, `greedy:human=LEVEL`)

Superseded by the fixed-card calibration below.

Win rate (conquest wins / games) of the stand-in, 800 games per cell (192 in field C). Field A: AIs greedy, wolf, hahn, all neutral. Field B: greedy vengeful, wolf trusting, hahn opportunist. Field C: P, greedy and wolf, all neutral.

| level | A esc | A fixed | B esc | B fixed | **mean A+B** | C esc | C fixed |
|---|---|---|---|---|---|---|---|
| off (no attitudes) | .174 | .180 | | | .177 | .026 | .005 |
| Easy | .432 | .738 | .448 | .764 | **.596** | .078 | .339 |
| Normal | .196 | .256 | .207 | .369 | **.257** | .031 | .036 |
| Hard | .104 | .079 | .111 | .130 | **.106** | .021 | .005 |

Turn-limit rate in field A, esc / fixed: off .084 / .006, Easy .256 / .029, Normal .117 / .015, Hard .072 / .004.

- Against heuristic AIs the levels hit the targets: Easy 60%, Normal 26% (a fair share is 25%), Hard 11% (the stand-in gets 18% without attitudes).
- The starting table gave Easy 45%, Normal 29% and Hard 17% (barely below no attitudes). Changes:
  - Easy: p_fade 0.6 → 0.9 and no leader pressure toward the human.
  - Normal: rest 0.15 → 0.1, range [−0.1, 0.4] → [−0.15, 0.35].
  - Hard: rest 0 → −0.15, range [−0.3, 0.1] → [−0.4, −0.05], leader pressure × 1.5. Hard AIs never warm to a human: they start wary, and the human's lead draws a gang-up.
- **Easy against MCTS is weak:** P still wins most games (the stand-in gets 8% with escalating cards and 34% with fixed, against 3% and 1% with no attitudes). The stand-in's placement score rises a lot (0.43 → 0.68), so MCTS lets it live but still wins. P weighs a friend's P(win) at β ≤ 0.8 of its own and fades it near the end, while a heuristic's ×0.1 multiplier simply stops its attacks.
- **Easy with escalating cards stalls a quarter of games.** The friendly AIs leave a weak human alone, and big stacks then trigger greedy's big-battle bug (below). Before the "friendship ends with two players left" rule it was 40%.

### Calibration with fixed cards (branch `difficulty`)

Fixed cards only, the four usual maps, 4 players, the big-stack fix in. Stand-in `greedy:human=LEVEL` (no attitudes of its own). Win rate = conquest wins / games. Runs in `runs/diff/` (`cal.sh`, `final.sh`, `h2.sh`; logs gzipped).

- **H** (heuristic AIs, the standard field without MCTS): greedy neutral, wolf neutral, greedy vengeful; 800 games per cell.
- **M** (with MCTS): P, greedy and wolf, all neutral; P = `mcts:selection=puct,rollout_policy=greedy,eval=learned`. 384 games for Easy and Normal (final values), 192 otherwise.
- **H2** (stress test, wolf-heavy): greedy trusting, wolf opportunist, wolf balancer; 800 games.

| level | H | M | M placement score | H2 |
|---|---|---|---|---|
| off (no attitudes) | .179 | .005 | .368 | .140 |
| Easy | **.627** | **.641** | .870 | .260 |
| Normal | **.246** | **.247** | .646 | .109 |
| Hard (unbiased) | .145 | .031 | .491 | .141 |
| Expert | .062 | .005 | .247 | .048 |

Standard errors: ±.017 (H, H2), ±.025 (M at 384 games), ±.013 near 0.03 at 192. Turn limits stay rare: at most 3 of 800 in H; 10 (Easy) and 7 (Normal) of 384 in M.

- **Targets met in H and M:** Easy about 60%, Normal about a fair share, Expert well below Hard (in M the win rates are both near zero, but the placement score halves, .49 → .25).
- **Hard (unbiased)** gives the stand-in .145 against heuristics, a bit below no attitudes (.179): the leader term gangs up on it as on any AI. Against MCTS it wins 3%.
- **What moved:** Easy's old values gave .81 in H with fixed cards (the first calibration averaged both card rules, and fixed cards were the generous half), Normal's .43. The leader term is the strongest lever: Easy now has leader pressure × 0.5 (× 0 gave .73–.81 for every range tried), and Normal rest 0 with the full [−0.3, 0.3] range and leader × 0.6 (× 1, i.e. Hard, gives .145; × 0.5 gives .241).
- **MCTS needed the mercy term.** Without it the levels barely moved the stand-in against MCTS (Easy .10–.13 even with β scaled ×10 for MCTS; Normal .005). 70% of Easy games ended in a duel the stand-in lost to MCTS. With mercy m the response is steep: Easy m = 0.3 / 0.45 / 0.6 / 1 gave .23 / .53 / .77 / .85; Normal m = 0.3 / 0.6 / 1 / 1.5 gave .04 / .06 / .29 / .59 (192 games each). Normal needs a larger m because its β sits near 0 or below (κ_harm × 1.5) and the heuristic AIs don't spare the human.
- **Field dependence (open):** in the wolf-heavy H2 the levels are much weaker (Easy .26, Normal .11, below Hard's .14). Wolf's attitude term is small by design (a blitz gains (attack_mult − 1) · P(win) · 0.1), a balancer has leader pressure 1.5, and at Hard a trusting AI stays warmer to the human than Normal's fixed range allows. Easy with no leader pressure reaches .44 in H2. Making the biased levels offsets from each AI's personality (instead of fixed ranges), or giving wolf a stronger attitude response, would reduce this; neither is done.

### Recalibration with the new greedy (2026-11-28, branch `retune`)

Greedy's defaults became `compact_weight=1, attack_threshold=0.7` (docs/notes.md, "Greedy retune"). Fields H and M exactly as above, same game counts. The stand-in is the new greedy too. Runs: `runs/retune/cal.sh`, `sweep.sh`; one-line summaries in `runs/retune/cal-summary.txt`.

| level | H | H score | M | M placement score |
|---|---|---|---|---|
| off (no attitudes) | .271 | .507 | .078 | .418 |
| Easy | .650 | .856 | .487 → **.622** (mercy 0.55) | .818 → .865 |
| Normal | .312 | .576 | .211 | .636 |
| Hard (unbiased) | .230 | .522 | .073 | .495 |
| Expert | .163 | .420 | .021 | .335 |

Standard errors as before (±.016 in H, ±.025 in M at 384 games). Turn limits: none in H; 6–8 of 384 for Easy and Normal in M.

- **Every level moved up in H by about as much as "off" (.179 → .271).** The stand-in got stronger, not the AIs kinder: with no attitudes it now beats a fair share, because wolf is the weakest seat in H. The order of levels holds: Easy > Normal > off > Hard > Expert.
- **Easy's MCTS mercy 0.5 → 0.55** (M .487 → .622; 0.6 gives .703, the response is still steep). H doesn't change, because mercy only acts on MCTS seats.
- **Normal kept.** H .312 is above the .25 target, but the heuristic knobs can't bring it to .25 without putting Normal below "off" and next to Hard: `h_leader` 0.8 / 1 gives .273 / .276, `h_rest=-0.1` .302, both .295, `h_max=0.2` .316. M .211 is 1.7 se under .25 (mercy 1.0 gives .242). If an absolute .25 in H matters more than Normal being kinder than "off", `h_leader=1` is the knob.
- MCTS lost ground in M: P scores .872 "off" (it was .960). See docs/notes.md.

### Homogeneous AI fields (2026-11-28, branch `retune`)

How much do the levels depend on the mix of AIs? The stand-in (`greedy:human=LEVEL`) against three copies of one AI kind: **GM** = 3 × P (`mcts:selection=puct,rollout_policy=greedy,eval=learned`), **GG** = 3 × greedy. Personality sets: all neutral, all vengeful, all trusting, all opportunist, all fearful, and mixed (vengeful, trusting, opportunist). Standard setup (four maps, 4 players, fixed cards). Runs: `runs/retune/homog.sh`; `runs/retune/table.py` builds these tables (`hom-table.md`).

Game counts: GG 800 per cell. GM 384 for the neutral Easy and Normal cells, the Easy mercy-off cell and the Normal personality cells; 192 for off, Hard, Expert and Normal mercy-off (win rates near 0). GM skips opportunist: in GG it is within noise of neutral. **The intervals are 95%**: ±.03 in GG; in GM ±.05 for rates near .5 at 384 games (±.04 would need about 600) and ±.01–.025 near 0 or 1.

Cells: win rate ± 95% CI / placement score / turn-limit games.

**GG (3 × greedy):**



**GM (3 × P):**

| AI personalities | off | Easy | Normal | Hard | Expert |
|---|---|---|---|---|---|
| neutral | 0.010 ±0.014 / 0.25 / 0 | 0.776 ±0.042 / 0.94 / 22 | 0.443 ±0.050 / 0.83 / 54 | 0.010 ±0.014 / 0.37 / 0 | 0.005 ±0.010 / 0.15 / 0 |
| vengeful |  | — | 0.440 ±0.050 / 0.83 / 47 | 0.010 ±0.014 / 0.34 / 0 | — |
| trusting |  | — | 0.510 ±0.050 / 0.85 / 42 | 0.000 ±0.000 / 0.36 / 0 | — |
| fearful |  | — | 0.938 ±0.024 / 0.99 / 13 | 0.010 ±0.014 / 0.28 / 0 | — |
| mixed |  | — | 0.565 ±0.050 / 0.85 / 28 | 0.010 ±0.014 / 0.33 / 0 | — |
| neutral, mercy off | | 0.125 ±0.033 / 0.62 / 0 | 0.016 ±0.018 / 0.30 / 0 | | |

Distance from the mixed-field calibration (stand-in win rate, homogeneous minus mixed; neutral sets):

| level | GG − H | GM − M |
|---|---|---|
| off | .250 − .271 = −.02 | .010 − .078 = −.07 |
| Easy | .666 − .650 = +.02 | .776 − .622 = **+.15** |
| Normal | .204 − .312 = **−.11** | .443 − .211 = **+.23** |
| Hard | .193 − .230 = −.04 | .010 − .073 = −.06 |
| Expert | .069 − .163 = **−.09** | .005 − .021 = −.02 |

**Findings:**
- **All-greedy is close to H at off and Easy**, but the biased levels are harsher there: Normal .20, Expert .07. In H, wolf's weak attitude response and its weaker play leave the stand-in more. All-greedy Normal (.20) is nearer the .25 target than H's .31.
- **Personality matters a lot at the biased levels and hardly at Hard.** GG Normal ranges from .12 (all fearful or trusting) to .39 (all vengeful); Easy from .52 to .79; Expert from .02 to .19. At Hard (unbiased) every set gives .19–.22. Vengeful AIs feud with each other and leave the human alone; trusting and fearful AIs make peace with each other, so the human takes more of the pressure. The mixed set behaves like neutral at every level.
- **All-MCTS is much more extreme in both directions.** With no mercy (off, Hard, Expert) the stand-in almost never wins (.00–.01), whatever the personalities: three searchers leave nothing. With mercy, it wins far more than in M: Easy .78, Normal .44. Mercy was calibrated in M, where one of three AIs is MCTS. With three MCTS seats the reluctance adds up, and Normal turns into an easy level.
- **Mercy stalls games in all-MCTS fields:** 22 of 384 Easy games and 54 of 384 Normal games (14%) hit the turn limit, against 0–1% elsewhere. Three AIs that don't want to attack the human fight each other to a standstill.
- **All-fearful MCTS at Normal is nearly a free win (.94).** The mercy factor `1 + β − leader·L_h` uses the AI's own leader pressure (scaled by the level). Fearful's is 0, so a leading human is never braked, and fear *raises* β toward a stronger player. Together, the more the human leads, the more the fearful MCTS spares it. In GG the same personality is the hardest set (.12), because there's no mercy term and fearful greedies appease each other. The personalities that brake the mercy (neutral, vengeful 0.5) give .44, trusting .51, mixed .57.
- **Mercy versus treatment (β).** In GM at Easy: no attitudes .010, β only (mercy off, `h_mcts=0`) .125, β plus mercy .776. At Normal: .010 → .016 → .443. Against MCTS, mercy does nearly all the work. β adds about .1 at Easy and nothing at Normal, as the "MCTS mercy" analysis predicted. Against heuristics (GG, no mercy), β alone gives the whole range (.07 to .67).

**Recommendations:**
- **Mercy should depend on the field.** As it stands, a level means very different things against one MCTS (M: Normal .21) and three (GM: .44). Options: divide each seat's mercy by the number of MCTS AIs still in the game, or calibrate the play server's default lineup and accept the spread. Which lineup the play server uses by default should decide this.
- **Biased levels shouldn't inherit the personality's leader pressure and fear toward a human.** Use the level's leader pressure directly (e.g. 0.6 × neutral's 0.5, not × the personality's), and drop fear and prey toward humans at biased levels, or cap their effect. That removes the fearful outlier and narrows the spread across personalities. Hard keeps the personality's values, as it should.
- **Don't retune the levels against a single field.** H, M, GG and GM disagree by up to .23. Report the spread, and tune against the lineups people will actually meet.

### Issues found

- **Fixed on branch `difficulty`** (see docs/notes.md): survivors beyond the table are now extrapolated. The original note:
- **Greedy never attacks with stacks above about 100 armies** (pre-existing, also with attitudes off). `BattleOdds::expected_survivors` clamps both sides to the 80-army table, so a 1,000-army blitz is charged about 920 expected losses and always scores negative. `p_win` scales the ratio, but the survivors don't. Under escalating cards this is the main cause of turn-limit games between heuristic agents (56% in greedy-only fields). Fixing it changes greedy's baseline and the golden logs, so it is left for master.
