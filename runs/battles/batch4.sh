#!/bin/bash
# Garrison battles with greedy judging garrison attacks by the typed battle estimate.
cd "$(dirname "$0")/../.."
export ARENA=runs/battles/arena-go GREEDY=greedy:garrison_odds=true
R=runs/battles/run.sh
$R g garr-go ',"battles":{"garrison":true}'
$R m garr-go ',"battles":{"garrison":true}'
