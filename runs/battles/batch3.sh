#!/bin/bash
# Experiment 4: squadrons (one naval unit type).
cd "$(dirname "$0")/../.."
export ARENA=runs/battles/arena-sq
R=runs/battles/run.sh
for f in g m; do
  $R $f sq3 ',"naval":{"squadrons":true,"squadron_capacity":3}'
  $R $f sq2 ',"naval":{"squadrons":true,"squadron_capacity":2}'
done
