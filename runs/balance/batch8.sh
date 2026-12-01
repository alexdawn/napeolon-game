#!/bin/bash
cd "$(dirname "$0")/../.."
R=runs/balance/run.sh
X=',"scenario_rules":{"fortresses":true},"nations":{"treaties":true,"uprisings":true,"decay":true,"defeat_reform":true'
M=/tmp/claude-1000/-home-alex-projects-strategy-game/436e5462-126a-49b9-9389-56e437cc1775/scratchpad/maps
for v in f1 f2 f3 f5; do MAP=$M/$v.json $R g $v "$X}"; done
MAP=$M/f2.json $R g f4 "$X,\"subsidies\":true,\"relations\":\"historical\"}"
