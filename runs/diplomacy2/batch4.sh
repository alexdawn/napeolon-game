#!/bin/bash
# Hopeful offers rarer (1 in 4 turns, margin 1, gain 2); with standing access.
cd "$(dirname "$0")/../.."
R=runs/diplomacy2/run.sh
export ARENA=runs/diplomacy2/arena-fix2
$R g fix2-stay ',"nations":{"access_stay":true}'
$R m fix2-stay ',"nations":{"access_stay":true}'
