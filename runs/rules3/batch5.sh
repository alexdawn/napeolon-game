#!/bin/bash
# Stuart in Southern England with an army of 3 (Southern England 7 -> 9 units): the same +2 units
# as Ireland, without a marshal keeping order in Ireland (Irish revolts stay possible).
cd "$(dirname "$0")/../.."
export ARENA=runs/rules3/arena-r3b MAP=runs/rules3/europe-naval-stuart-se3.json
R=runs/rules3/run.sh
$R g stuart-se3 '' & $R m stuart-se3 '' & wait
