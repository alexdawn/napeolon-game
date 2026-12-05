#!/bin/bash
# Garrison battles with the final greedy (garrison_odds default), alone and with options 1, 2, 4.
cd "$(dirname "$0")/../.."
export ARENA=runs/battles/arena-garr2
R=runs/battles/run.sh
for f in g m; do
  $R $f garr2 ',"battles":{"garrison":true}'
  $R $f garr2-mdie ',"battles":{"garrison":true},"units":{"marshal_die":true}'
  $R $f garr2-inf2 ',"battles":{"garrison":true},"units":{"infantry_attack":2}'
  $R $f garr2-sq3 ',"battles":{"garrison":true},"naval":{"squadrons":true,"squadron_capacity":3}'
done
