#!/bin/bash
cd "$(dirname "$0")/../.."
R=runs/balance/run.sh
X=',"scenario_rules":{"fortresses":true,"income_scale":5},"nations":{"treaties":true,"uprisings":true,"decay":true,"defeat_reform":true,"join_fraction":0.25,"subsidies":true,"relations":"historical"}'
M=/tmp/claude-1000/-home-alex-projects-strategy-game/436e5462-126a-49b9-9389-56e437cc1775/scratchpad/maps
for v in i1 i2 i4; do for f in g a; do MAP=$M/$v.json $R $f $v "$X"; done; done
