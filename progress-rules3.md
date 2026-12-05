# Rules round 3 (branch `rules3`): status

Spec: the user's brief (counter offers, overstay unrest to the host, staying regardless when access
ends, rookie marshals, Britain's 3rd marshal, slower level-ups after the turn). Runs:
`runs/rules3/run.sh FIELD NAME 'RULES'` (g = 7 greedy 600 games seed 71, m = mixed 210 games seed 72).
Baseline: `runs/rules3/batch0.sh` (master binary `arena-base` and map copy `europe-naval-base.json`).

## Steps
- [ ] baseline runs (g-base, m-base)
- [ ] engine: counter offers (Phase::Respond, `counter`)
- [ ] engine: overstay unrest to the host (option)
- [ ] engine: access ends -> leave or stay regardless (Phase::AccessEnd)
- [ ] engine: rookie marshals, Britain's 3rd marshal, rookie name lists, slower level-ups after the turn
- [ ] agents (greedy, MCTS, wolf/hahn)
- [ ] play prompt, godot describe, viewer, log-format
- [ ] measurements (+ standard errors), preset values
- [ ] docs (europe.md, notes.md, rules-play.md, plan.md), test suites

## Design decisions
(filled in as built)
