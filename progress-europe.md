# Europe phase 4 (naval under Napoleonic rules) + treasury — progress

Branch `europe` (from master 80b37a7). Runs under `runs/europe6/`.

## Design (decided while building)
- Ship: `units: Kinds` typed cargo (`cargo` = total kept), `group: ShipId`, `marshal: Option<MarshalId>` (army transport).
- Marshal: `aboard: bool` while at sea (territory None, away 0).
- Actions (additive): `LoadUnits{ship,from,units}`, `Embark{marshal,ship}`, `MoveGroup{ship,to}`,
  `JoinGroup{ship,into}`, `SplitShip{ship}`, `UnloadGroup{ship,to}`, `Bank` (treasury).
- Battle ruleset landings: `ArmyBattle.landing` party (units at sea), join phase for land armies,
  auto-fought to the end (no attacker retreat), defender joins/retreats by standing rules,
  `naval.landing_first_round` flag.
- Garrison cap on unload: excess stays aboard / joins landed marshal's army.

## Status
- [x] A1 typed cargo (engine, tests)
- [x] A2 embark
- [x] A3 groups (canonical legal list: one join per group into the sea's first group, one split per group)
- [x] A4 landings as battles (auto-fought after the join phase; `naval.landing_first_round`)
- [x] A5 garrison cap
- [~] A6 agents: greedy `greedy_landing.rs` (stateless marshal landing plan), bank rule in util; MCTS keeps group/embark/bank moves; wolf/hahn never use ships (legal)
- [x] A7 logs/viewer/godot/arena features (docs/log-format.md updated)
- [ ] A8 measurements
- [ ] B treasury (engine, agents, measure)
- [ ] docs

## Next step
Tune greedy landings (follow-up value added), then measurements (runs/europe6, tools/landing_stats.py).
Base binary for "before": /tmp/claude-1000/base (git archive 80b37a7).
