# Diplomacy round (branch `diplomacy`): status

Spec: plan.md, "Diplomacy round (user, 2026-12-01)". Runs: `runs/diplomacy/run.sh FIELD NAME 'RULES'`
(g = 7 greedy 600 games, m = mixed greedy/wolf/MCTS 30 deals), `python3 runs/diplomacy/table.py`.

## Design decisions
- Human/AI responses (user guidance 2026-12-01): an offer puts the game in `Phase::Respond`; the acting
  seat (`GameState::actor()`) is the responder, who answers at once with `respond {from, accept}`; then the
  proposer's turn resumes in the phase it was in. AIs answer by the shared rule. Logged as actions
  (`player` = acting seat). Drivers ask `actor()`, not `current`.
- Breaking a treaty is an explicit action `break_treaty {with}` (attack phase), after which attacks are legal;
  avoids accidental breaks by agent plans and keeps a clear UI confirmation.
- All treaties keep the pair at peace; access and trade add to that. Access is mutual.
- Non-annexing moves: `march_through {marshal, via, to}`: two marches through a partner territory, never
  stopping there (no foreign units on a territory, so no forage/supply rules needed there).
- Payment sweeteners leave the proposer's pool only on acceptance; the receiver gets them at its next turn.

## Steps
- [x] engine: rules, treaties in state, offers/respond, break, march through, general subsidies, passive unrest
- [x] agents: diplomacy module (deal value, accept, propose, subsidy rule), greedy break rule, MCTS filters
- [ ] scenario data (unrest_rebels, passive), attitudes tracker on betrayals
- [ ] tests (engine, ai), play prompt fields, docs/log-format, viewer + godot readers, features
- [ ] measurements (before/after, deals, breaks, subsidies, Britain unrest)
- [ ] docs (europe.md, notes.md, plan.md), final test suites

## Baseline (master 30b778b, preset)
| run | TL | rounds | Fra | Bri | Aus | Pru | Rus | Spa | Ott |
|---|---|---|---|---|---|---|---|---|---|
| g-base | 32% | 25.6 | .403 | .506 | .540 | .583 | .519 | .516 | .434 |
