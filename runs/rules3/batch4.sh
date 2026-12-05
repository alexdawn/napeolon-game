#!/bin/bash
# Mixed field: Stuart in Ireland (adopted map) with 1 win a level, to see what lengthens the mixed games.
cd "$(dirname "$0")/../.."
export ARENA=runs/rules3/arena-r3b MAP=runs/rules3/europe-naval-stuart-ireland.json
R=runs/rules3/run.sh
$R m stuart2-lw1 ',"marshals":{"level_wins":1}'
