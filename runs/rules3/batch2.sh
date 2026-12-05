#!/bin/bash
# r3b: final agents (guest cost with host unrest, host breaks for overstaying guests);
# isolation in the 7-greedy field: no rookies (dead stay dead), 1 win a level (after the turn),
# the old levels (1 win, at once).
cd "$(dirname "$0")/../.."
export ARENA=runs/rules3/arena-r3b
R=runs/rules3/run.sh
$R g r3b '' & $R g norookie ',"marshals":{"rookies":false,"dead_stay_dead":true}' & wait
$R g lw1 ',"marshals":{"level_wins":1}' & $R g oldlevels ',"marshals":{"level_wins":1,"level_after_turn":false}' & wait
$R m r3b ''
