#!/bin/bash
# Experiment 3: garrison battles, alone and with experiments 1/2.
cd "$(dirname "$0")/../.."
export ARENA=runs/battles/arena-garr
R=runs/battles/run.sh
for f in g m; do
  $R $f garr ',"battles":{"garrison":true}'
  $R $f garr-mdie ',"battles":{"garrison":true},"units":{"marshal_die":true}'
  $R $f garr-inf2 ',"battles":{"garrison":true},"units":{"infantry_attack":2}'
done
