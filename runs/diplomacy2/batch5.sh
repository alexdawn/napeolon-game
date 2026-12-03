#!/bin/bash
# Late-game peace factor (peace worth less over the last 10 rounds); preset with standing access on.
cd "$(dirname "$0")/../.."
R=runs/diplomacy2/run.sh
export ARENA=runs/diplomacy2/arena-fix3
$R g fix3 ''
$R m fix3 ''
