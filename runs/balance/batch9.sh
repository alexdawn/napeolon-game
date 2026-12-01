#!/bin/bash
cd "$(dirname "$0")/../.."
R=runs/balance/run.sh
X=',"scenario_rules":{"fortresses":true},"nations":{"treaties":true,"uprisings":true,"decay":true,"defeat_reform":true,"join_fraction":0.25'
M=/tmp/claude-1000/-home-alex-projects-strategy-game/436e5462-126a-49b9-9389-56e437cc1775/scratchpad/maps
MAP=$M/g1.json $R g g1 "$X}"
MAP=$M/g1.json $R g g2 "$X,\"subsidies\":true,\"relations\":\"historical\"}"
MAP=$M/g3.json $R g g3 "$X,\"subsidies\":true,\"relations\":\"historical\"}"
MAP=$M/g3.json $R g g4 "$X}"
