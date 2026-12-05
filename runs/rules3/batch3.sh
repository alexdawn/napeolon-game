#!/bin/bash
# Britain's third marshal with an army of his own: Stuart in Ireland leading 2 (Ireland 1 -> 3 units).
cd "$(dirname "$0")/../.."
export ARENA=runs/rules3/arena-r3b MAP=runs/rules3/europe-naval-stuart-ireland.json
R=runs/rules3/run.sh
$R g stuart2 '' & $R m stuart2 '' & wait
