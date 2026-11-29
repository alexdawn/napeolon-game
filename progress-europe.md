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
- [ ] A1 typed cargo
- [ ] A2 embark
- [ ] A3 groups
- [ ] A4 landings as battles
- [ ] A5 garrison cap
- [ ] A6 agents
- [ ] A7 logs/viewer/godot
- [ ] A8 measurements
- [ ] B treasury (engine, agents, measure)
- [ ] docs

## Next step
Engine: Ship/Marshal fields + actions.
