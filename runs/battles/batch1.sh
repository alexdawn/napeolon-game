#!/bin/bash
# Experiments 1 (infantry attack 2) and 2 (marshal die), alone and combined.
cd "$(dirname "$0")/../.."
export ARENA=runs/battles/arena-opt12
R=runs/battles/run.sh
for f in g m; do
  $R $f inf2 ',"units":{"infantry_attack":2}'
  $R $f mdie ',"units":{"marshal_die":true}'
  $R $f inf2s3 ',"units":{"infantry_attack":2,"supported_attack":3}'
  $R $f inf2-mdie ',"units":{"infantry_attack":2,"marshal_die":true}'
done
