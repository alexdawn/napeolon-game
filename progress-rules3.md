# Rules round 3 (branch `rules3`): status

Spec: the user's brief (counter offers, overstay unrest to the host, staying regardless when access
ends, rookie marshals, Britain's 3rd marshal, slower level-ups after the turn). Runs:
`runs/rules3/run.sh FIELD NAME 'RULES'` (g = 7 greedy 600 games seed 71, m = mixed 210 games seed 72).
Baseline: `runs/rules3/batch0.sh` (master binary `arena-base` and map copy `europe-naval-base.json`).

## Steps
- [x] baseline runs (g-base, m-base); tools/rules3_stats.py (SE per nation, counters, stays, rookies)
- [x] engine: counter offers (Phase::Respond, `counter`)
- [x] engine: overstay unrest to the host (option)
- [x] engine: access ends -> leave or stay regardless (Phase::AccessEnd)
- [x] engine: rookie marshals, Britain's 3rd marshal, rookie name lists, slower level-ups after the turn
- [x] agents (greedy, MCTS, wolf/hahn via util::scenario_action / diplomacy::interlude_action)
- [x] play prompt, godot describe/replay, viewer (+test), log-format
- [x] runs batch0..batch5 (r3a, r3b, isolation, Stuart variants)
- [x] measurements (+ standard errors), preset values (docs/notes.md)
- [x] docs (europe.md, notes.md, rules-play.md, plan.md), test suites

## Design decisions
- Counter: `counter {from, deal, rounds, payment}` by the responder; payment always from the proposer's pool; one per offer
  (`Offer::countered`); actor() = proposer then; `respond {from: responder}`; event `offer_countered`, `offer_answered.counter`.
- AI counters: minimal payment making the deal worth > 0 to the responder (or half/2 rounds, or another kind), only if the
  proposer accepts it by the public rule (AI) or it is positive for a human proposer on its own merits.
- Overstay unrest to the host: `nations.overstay_host_unrest`; event `overstay.host_unrest`.
- Access end: `nations.access_end_choice`; expiry or a break by the host queues guests (`access_lost`), Phase::AccessEnd
  with the guest acting (`access_end {marshal, stay}`); the breaker's own guests are expelled as before. Staying = breach
  (break_between: unrest+betrayal, all treaties end) + an auto-resolved typed battle to the end vs everything else on the
  territory (salvo, no walls, no retreat); win -> territory taken; loss -> marshal lost. Not allowed on the host's last territory.
- Agents stay only if p_win >= .85 and p * worth > 2 * (break_cost + .5 losses).
- Rookies: `marshals.rookies` (+`rookie_turns` 2); slot keeps id, `Marshal::rookie` index into `NationDef::rookies`;
  `GameState::marshal_name`; event `marshal_rookie`. Levels: `level_wins` 2, `level_after_turn` (Marshal::earned -> pending at
  every turn end); `marshal_victory.no_level`.
- Britain: Stuart in Southern England, army 3 (Southern England 7 -> 9 units): Britain .402 g / .353 m. Tried: S. England with 1 (no new units) .386 / .321; Ireland with 2 (+2) .417 / .340 but it stops Irish revolts.
