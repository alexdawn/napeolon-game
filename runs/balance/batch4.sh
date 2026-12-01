#!/bin/bash
cd "$(dirname "$0")/../.."
R=runs/balance/run.sh
F='"scenario_rules":{"fortresses":true}'
for v in t1 t2 t3 t4; do MAP=/tmp/claude-1000/-home-alex-projects-strategy-game/436e5462-126a-49b9-9389-56e437cc1775/scratchpad/maps/$v.json $R g fort-$v ",$F,\"nations\":{\"treaties\":true}"; done
