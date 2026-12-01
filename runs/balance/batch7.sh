#!/bin/bash
cd "$(dirname "$0")/../.."
R=runs/balance/run.sh
X=',"scenario_rules":{"fortresses":true},"nations":{"treaties":true,"uprisings":true,"decay":true,"defeat_reform":true'
M=/tmp/claude-1000/-home-alex-projects-strategy-game/436e5462-126a-49b9-9389-56e437cc1775/scratchpad/maps
MAP=$M/e1.json $R g e1 "$X}"
MAP=$M/e2.json $R g e2 "$X}"
MAP=$M/e_vs.json $R g e3 "$X,\"subsidies\":true,\"relations\":\"historical\"}"
MAP=$M/e4.json $R g e4 "$X,\"subsidies\":true,\"relations\":\"historical\"}"
