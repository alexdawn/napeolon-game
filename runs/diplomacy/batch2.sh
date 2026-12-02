#!/bin/bash
# Trade income and limit; break cost with the counterattack term.
cd "$(dirname "$0")/../.."
R=runs/diplomacy/run.sh
$R g break2 ',"nations":{"breakable":true}'
$R g diplo-t1 ',"nations":{"diplomacy":true,"trade_income":1}'
$R g diplo-m1 ',"nations":{"diplomacy":true,"trade_max":1}'
$R g diplo-t1m1 ',"nations":{"diplomacy":true,"trade_income":1,"trade_max":1}'
for x in break2 diplo-t1 diplo-m1 diplo-t1m1; do python3 tools/diplomacy_stats.py runs/diplomacy/g-$x/logs --out runs/diplomacy/g-$x/diplomacy.txt > /dev/null; done
